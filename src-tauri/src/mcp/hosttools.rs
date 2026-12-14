//! Server-level tools for the agents: host status, logs, Docker containers, git history of the app,
//! monitor history, the investigations of the server. Read-only except `investigation_note`,
//! `investigation_close` and `investigation_resume`, which only write in Skipper.
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use super::tools::Output;
use super::AgentSession;
use crate::manager::AppState;
use crate::sinlog::logs::{self, LogKind};

pub const NOTE: &str = "investigation_note";
pub const CLOSE: &str = "investigation_close";
pub const RESUME: &str = "investigation_resume";
pub const LIST: &str = "investigation_list";
pub const GET: &str = "investigation_get";
pub const NAMES: &[&str] = &["host_status", "logs_tail", "logs_search", "laravel_errors", "web_stats", "docker_status", "docker_logs", "git_log", "health_history", NOTE, CLOSE, RESUME, LIST, GET];
/// Only for a session working on an investigation (never in the fleet or the Assistente).
pub const SESSION_ONLY: &[&str] = &[NOTE, CLOSE, RESUME];

fn tool(name: &str, title: &str, description: &str, props: Value, required: &[&str], read_only: bool) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": { "type": "object", "properties": props, "required": required, "additionalProperties": false },
        "annotations": { "readOnlyHint": read_only, "destructiveHint": false, "idempotentHint": read_only, "openWorldHint": false },
    })
}

pub fn definitions() -> Vec<Value> {
    let source = json!({ "type": "string", "enum": ["laravel", "caddy", "nginx_access", "nginx_error", "journal"], "description": "laravel = the app's storage/logs/*.log (daily files too); caddy = /var/log/caddy (the usual web server; requests shown compact); journal = a systemd unit (needs `unit`, e.g. caddy, php8.3-fpm)." });
    let unit = json!({ "type": "string", "description": "systemd unit for source=journal, e.g. php8.3-fpm or sinlog-queue@default." });
    let app = json!({ "type": "string", "description": "Laravel app, when the server has more than one: its name or folder (see the server's apps). Default: the app this session works on." });
    vec![
        tool("host_status", "Stato del server", "The server's host: OS, uptime, load per CPU, memory, disks, systemd services (failed ones first), HTTPS certificates, plus the last monitor verdict. Read-only.", json!({}), &[], true),
        tool(
            "logs_tail",
            "Ultime righe di log",
            "The last lines of a log (newest file). Secrets and personal data are masked.",
            json!({ "source": source, "unit": unit, "app": app, "lines": { "type": "integer", "minimum": 1, "maximum": 2000, "description": "Default 200." } }),
            &["source"],
            true,
        ),
        tool(
            "logs_search",
            "Cerca nei log",
            "Searches a text (case-insensitive; `regex` for extended regex) in the logs of the last `days` (rotated and gzipped files too), newest first. Use it to find an order code, a user id, an exception class.",
            json!({ "source": source, "unit": unit, "app": app, "pattern": { "type": "string" }, "regex": { "type": "boolean" }, "days": { "type": "integer", "minimum": 1, "maximum": 62, "description": "Default 7." }, "limit": { "type": "integer", "minimum": 1, "maximum": 2000, "description": "Default 200 lines." } }),
            &["source", "pattern"],
            true,
        ),
        tool(
            "laravel_errors",
            "Errori Laravel raggruppati",
            "Errors and warnings of the Laravel log in the last `days`, grouped by exception class and message (numbers and quoted values normalized): count, first and last time, where it was thrown, a sample. Start here to see what is failing.",
            json!({ "days": { "type": "integer", "minimum": 1, "maximum": 62, "description": "Default 1." }, "app": app }),
            &[],
            true,
        ),
        tool(
            "web_stats",
            "Statistiche del web server",
            "From the newest requests of the web server's access log (Caddy, or nginx when there is no Caddy): sites, status classes, paths with 5xx answers, most requested and slowest paths.",
            json!({ "lines": { "type": "integer", "minimum": 100, "maximum": 20000, "description": "Default 5000." } }),
            &[],
            true,
        ),
        tool(
            "docker_status",
            "Container Docker",
            "Docker on the server (when installed): every container with compose project and service, image, state, health, status text, published ports, restart count and policy, exit code, OOM kill, start time; disk usage of images, containers, volumes and build cache; the problems the monitor alerts on. Environment variables are never included. Read-only.",
            json!({}),
            &[],
            true,
        ),
        tool(
            "docker_logs",
            "Log di un container",
            "The last lines of a Docker container's log (stdout and stderr, with timestamps). `container` is the name from docker_status; `since` e.g. '30m', '2h' or '2026-11-10T08:00:00'; `grep` keeps the lines containing a text (case-insensitive). Secrets and personal data are masked.",
            json!({ "container": { "type": "string" }, "lines": { "type": "integer", "minimum": 1, "maximum": 2000, "description": "Default 200." }, "since": { "type": "string" }, "grep": { "type": "string" } }),
            &["container"],
            true,
        ),
        tool(
            "git_log",
            "Storia git dell'app",
            "Recent commits of the application's repository (what was deployed and when): hash, date, author, subject; `path` limits to a file or folder, `stat` adds the changed files.",
            json!({ "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Default 20." }, "path": { "type": "string" }, "since": { "type": "string", "description": "e.g. '3 days ago', '2026-11-01'." }, "stat": { "type": "boolean" } }),
            &[],
            true,
        ),
        tool(
            "health_history",
            "Storia del monitoraggio",
            "Skipper's monitor samples of this server and its resources over the last `hours`: level changes and disk, load, memory, queue figures (downsampled). Tells you when a problem started.",
            json!({ "hours": { "type": "integer", "minimum": 1, "maximum": 720, "description": "Default 24." } }),
            &[],
            true,
        ),
        tool(
            NOTE,
            "Nota nell'indagine",
            "Writes a finding in the history of the investigation this session works on («Nuova indagine»), visible to the user in Skipper: what you checked, what you found, the likely cause. Only for sessions started from an investigation. Personal data is masked.",
            json!({ "text": { "type": "string" } }),
            &["text"],
            false,
        ),
        tool(
            CLOSE,
            "Chiudi l'indagine",
            "Closes the investigation this session works on. `outcome`: cause, evidence (logs, queries, lines), what was fixed or what is left to do. `reply`: a draft reply to the customer in Italian, plain and without technical details, in the formality the brief says (lei, tu or voi), without signature. Call it when the investigation is over (cause found, fixed, or nothing more to do here) or when the user asks; calling it again updates the outcome. The user sees it in Skipper and can reopen it. Personal data is masked.",
            json!({ "outcome": { "type": "string" }, "reply": { "type": "string" } }),
            &["outcome"],
            false,
        ),
        tool(
            RESUME,
            "Riprendi un'indagine",
            "Ties this session to an investigation already in Skipper on this server (id from `investigation_list`), reopening it if closed: then `investigation_brief` (on this Mac), `investigation_note` and `investigation_close` work on it. Use it when the user asks to continue an investigation.",
            json!({ "id": { "type": "string" } }),
            &["id"],
            false,
        ),
        tool(
            LIST,
            "Indagini del server",
            "The investigations of this server in Skipper (customer reports, the user's and the team's), newest first: id, title, status, date, who opened it, the start of the outcome. Use it to find similar past cases.",
            json!({ "status": { "type": "string", "enum": ["aperta", "chiusa"] }, "query": { "type": "string", "description": "Words to find in title, report and outcome." }, "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Default 20." } }),
            &[],
            true,
        ),
        tool(
            GET,
            "Leggi un'indagine",
            "One investigation of this server: the report (personal data masked), status, outcome and history. Id from `investigation_list`.",
            json!({ "id": { "type": "string" } }),
            &["id"],
            true,
        ),
    ]
}

fn arg<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())
}

fn int(args: &Value, k: &str) -> Option<i64> {
    args.get(k).and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
}

fn out(v: Value, rows: Option<usize>) -> Output {
    let s = v.to_string();
    let text = if s.len() > 60_000 {
        let mut cut = 60_000;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        format!("{}… [risultato tagliato: restringi la richiesta]", &s[..cut])
    } else {
        s
    };
    Output { text, rows }
}

/// The app folder of the log tools: the one asked for (`app`: name or folder of one of the
/// server's apps, nothing else), otherwise the session's, otherwise the server's default one.
async fn app_path(state: &AppState, session: &AgentSession, args: &Value) -> Result<Option<String>> {
    if let Some(a) = arg(args, "app").map(str::trim).filter(|a| !a.is_empty()) {
        let server = state.store.get_server(&session.server_id).await?;
        let resources = state.store.resources_of(&server.id).await.unwrap_or_default();
        return server.resolve_app(&resources, Some(a));
    }
    if let Some(w) = &session.work {
        return Ok(Some(w.root.clone()));
    }
    Ok(state.store.get_server(&session.server_id).await.ok().and_then(|s| s.app_path).filter(|p| !p.trim().is_empty()))
}

pub async fn call(state: &AppState, session: &AgentSession, name: &str, args: &Value) -> Result<Output> {
    match name {
        "host_status" => {
            let (_, target) = state.ssh_target(&session.server_id).await?;
            let o = crate::sinlog::host::overview(&state.ssh, &target).await?;
            let mut services: Vec<&crate::sinlog::host::Service> = o.services.iter().filter(|s| s.relevant || s.active == "failed").collect();
            services.sort_by_key(|s| s.active != "failed");
            let monitor = state.monitor.entry(&session.server_id).map(|e| json!({ "level": e.check.level, "notes": e.check.notes, "checkedAt": chrono::DateTime::from_timestamp(e.at, 0).map(|d| d.to_rfc3339()) }));
            Ok(out(
                json!({
                    "hostname": o.hostname, "os": o.os, "uptimeHours": o.uptime_secs / 3600, "load": o.load, "cpus": o.cpus,
                    "memory": { "totalMb": o.mem_total / 1_048_576, "availableMb": o.mem_available / 1_048_576, "swapUsedMb": (o.swap_total - o.swap_free) / 1_048_576 },
                    "disks": o.disks.iter().map(|d| json!({ "mount": d.mount, "percent": d.percent, "availableGb": d.available / 1_073_741_824 })).collect::<Vec<_>>(),
                    "services": services.iter().map(|s| json!({ "unit": s.unit, "active": s.active, "sub": s.sub, "restarts": s.restarts, "since": s.since, "memoryMb": s.memory.map(|m| m / 1_048_576) })).collect::<Vec<_>>(),
                    "certificates": o.certs,
                    "monitor": monitor,
                }),
                None,
            ))
        }
        "logs_tail" | "logs_search" => {
            let kind = LogKind::parse(arg(args, "source").ok_or_else(|| anyhow!("manca «source»"))?, arg(args, "unit"))?;
            let app = app_path(state, session, args).await?;
            let cmd = if name == "logs_tail" {
                logs::tail_command(&kind, app.as_deref(), int(args, "lines").unwrap_or(200) as u32)?
            } else {
                let pattern = arg(args, "pattern").ok_or_else(|| anyhow!("manca «pattern»"))?;
                let regex = args.get("regex").and_then(|v| v.as_bool()).unwrap_or(false);
                logs::search_command(&kind, app.as_deref(), pattern, regex, int(args, "days").unwrap_or(7) as u32, int(args, "limit").unwrap_or(200) as u32)?
            };
            let raw = logs::run(&session.ssh, &cmd).await?;
            let text = logs::mask(&if kind == LogKind::Caddy { logs::compact_caddy(&raw) } else { raw });
            let n = text.lines().count();
            Ok(out(json!({ "lines": n, "text": if text.is_empty() { "(nessuna riga)".to_string() } else { text } }), Some(n)))
        }
        "laravel_errors" => {
            let app = app_path(state, session, args).await?;
            let days = int(args, "days").unwrap_or(1).clamp(1, 62) as u32;
            let mut e = logs::laravel_errors(&session.ssh, app.as_deref(), days).await?;
            for g in &mut e.groups {
                g.sample = logs::mask(&g.sample);
                g.message = logs::mask(&g.message);
            }
            e.groups.truncate(50);
            let n = e.groups.len();
            Ok(out(json!({ "days": days, "folder": e.dir, "files": e.files, "groups": e.groups, "truncated": e.truncated }), Some(n)))
        }
        "web_stats" => {
            let st = logs::web_stats(&session.ssh, int(args, "lines").unwrap_or(5000) as u32).await?;
            let n = st.lines as usize;
            Ok(out(serde_json::to_value(&st)?, Some(n)))
        }
        "docker_status" => {
            use crate::sinlog::docker;
            let o = docker::overview(&crate::sinlog::runner::Runner::Ssh(session.ssh.clone()), true).await?;
            if let Some(e) = o.error {
                bail!("{e}");
            }
            let now = chrono::Utc::now();
            let problems: Vec<String> = o.containers.iter().filter_map(|c| docker::problem_of(c, now)).collect();
            let n = o.containers.len();
            Ok(out(json!({ "containers": o.containers, "diskUsage": o.df, "problems": problems }), Some(n)))
        }
        "docker_logs" => {
            let container = arg(args, "container").ok_or_else(|| anyhow!("manca «container»"))?;
            let raw = crate::sinlog::docker::logs_snapshot(&crate::sinlog::runner::Runner::Ssh(session.ssh.clone()), container, int(args, "lines").unwrap_or(200) as u32, arg(args, "since"), arg(args, "grep")).await?;
            let text = logs::mask(&raw);
            let n = text.lines().count();
            Ok(out(json!({ "container": container, "lines": n, "text": if text.is_empty() { "(nessuna riga)".to_string() } else { text } }), Some(n)))
        }
        "git_log" => {
            let top = match session.work.as_ref().and_then(|w| w.git.as_ref()) {
                Some(g) => g.top.clone(),
                None => bail!("la cartella dell'app non è un repository git (o non è configurata nel server)"),
            };
            let limit = int(args, "limit").unwrap_or(20).clamp(1, 100);
            let mut cmd = format!("git --no-pager -C {} log --no-color -n {limit} --date=iso-strict --format='%h%x09%ad%x09%an%x09%s'", crate::drivers::dump::sh_quote(&top));
            if args.get("stat").and_then(|v| v.as_bool()).unwrap_or(false) {
                cmd.push_str(" --name-status");
            }
            if let Some(s) = arg(args, "since") {
                cmd.push_str(&format!(" --since={}", crate::drivers::dump::sh_quote(s)));
            }
            if let Some(p) = arg(args, "path") {
                cmd.push_str(&format!(" -- {}", crate::drivers::dump::sh_quote(p)));
            }
            let o = session.ssh.exec(&cmd).await?;
            if o.exit_code != Some(0) {
                bail!("git log: {}", o.stderr.trim());
            }
            let text = logs::mask(&o.stdout);
            let n = text.lines().filter(|l| l.contains('\t')).count();
            Ok(out(json!({ "repository": top, "format": "hash<TAB>date<TAB>author<TAB>subject (then changed files with stat)", "text": text }), Some(n)))
        }
        "health_history" => {
            let hours = int(args, "hours").unwrap_or(24).clamp(1, 720);
            let since = chrono::Utc::now().timestamp() - hours * 3600;
            let mut ids: Vec<(String, String)> = vec![(session.server_id.clone(), format!("{} (host)", session.server_name))];
            ids.extend(state.store.resources_of(&session.server_id).await?.into_iter().map(|c| (c.id, c.name)));
            let mut series = vec![];
            for (id, name) in ids {
                let s = state.store.health_samples(&id, since).await?;
                if s.is_empty() {
                    continue;
                }
                // Level changes in full, figures downsampled to about 60 points.
                let mut changes = vec![];
                let mut prev: Option<&str> = None;
                for x in &s {
                    if prev != Some(x.level.as_str()) {
                        changes.push(json!({ "at": chrono::DateTime::from_timestamp(x.ts, 0).map(|d| d.to_rfc3339()), "level": x.level }));
                        prev = Some(&x.level);
                    }
                }
                let step = s.len().div_ceil(60).max(1);
                let points: Vec<Value> = s
                    .iter()
                    .step_by(step)
                    .map(|x| json!({ "at": chrono::DateTime::from_timestamp(x.ts, 0).map(|d| d.to_rfc3339()), "level": x.level, "latencyMs": x.latency_ms, "diskPct": x.disk_pct, "loadPerCpu": x.load_per_cpu, "memAvailPct": x.mem_avail_pct, "redisMemPct": x.redis_mem_pct, "jobsPending": x.jobs_pending, "failed24h": x.failed_24h }))
                    .collect();
                series.push(json!({ "name": name, "levelChanges": changes, "samples": points }));
            }
            let n = series.len();
            if n == 0 {
                return Ok(out(json!({ "hours": hours, "note": "nessun campione: il server non è monitorato in Skipper" }), Some(0)));
            }
            Ok(out(json!({ "hours": hours, "series": series }), Some(n)))
        }
        NOTE => {
            let text = arg(args, "text").ok_or_else(|| anyhow!("manca «text»"))?;
            if session.investigation.lock().unwrap().is_none() {
                bail!("questa sessione non lavora su un'indagine di Skipper: scrivi le conclusioni nella risposta");
            }
            let text: String = crate::mcp::mask::free_text(text).chars().take(4000).collect();
            super::investigate::note_session(state, session, &format!("Agente: {text}")).await;
            Ok(Output { text: "Nota aggiunta all'indagine.".into(), rows: None })
        }
        CLOSE => {
            let outcome = arg(args, "outcome").ok_or_else(|| anyhow!("manca «outcome»"))?;
            let id = session.investigation.lock().unwrap().clone().ok_or_else(|| {
                anyhow!("questa sessione non lavora su un'indagine di Skipper: se l'utente vuole chiuderne una, trovala con investigation_list e collegala con investigation_resume")
            })?;
            let outcome = crate::mcp::mask::free_text(outcome);
            let reply = arg(args, "reply").map(crate::mcp::mask::free_text);
            let inv = super::investigate::close(state, &id, &outcome, reply.as_deref(), &super::investigate::agent_name(session)).await?;
            let shared = crate::team::investigations::publish(state, &inv.id).await;
            Ok(Output { text: format!("Indagine «{}» chiusa con l'esito.{}", inv.title, shared), rows: None })
        }
        RESUME => {
            let id = arg(args, "id").ok_or_else(|| anyhow!("manca «id»"))?;
            let inv = super::investigate::resume(state, session, id).await?;
            let next = if session.local { "Chiama investigation_brief per la segnalazione e gli screenshot." } else { "Leggi la segnalazione con investigation_get." };
            Ok(Output { text: format!("Sessione collegata all'indagine «{}» ({}). {next}", inv.title, inv.status), rows: None })
        }
        LIST => {
            let limit = int(args, "limit").unwrap_or(20).clamp(1, 100) as usize;
            let status = arg(args, "status");
            let query = arg(args, "query").map(str::to_lowercase);
            let words: Vec<&str> = query.as_deref().map(|q| q.split_whitespace().collect()).unwrap_or_default();
            let current = session.investigation.lock().unwrap().clone();
            let v: Vec<Value> = super::investigate::list(state, Some(&session.server_id))
                .await?
                .into_iter()
                .filter(|i| status.is_none_or(|s| i.status == s))
                .filter(|i| {
                    let hay = format!("{} {} {}", i.title, i.sent_text, i.outcome).to_lowercase();
                    words.iter().all(|w| hay.contains(w))
                })
                .take(limit)
                .map(|i| {
                    let outcome: String = i.outcome.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(200).collect();
                    json!({
                        "id": i.id, "title": crate::mcp::mask::free_text(&i.title), "status": i.status, "created": i.created,
                        "by": i.by, "outcome": crate::mcp::mask::free_text(&outcome), "current": current.as_deref() == Some(i.id.as_str()),
                    })
                })
                .collect();
            let n = v.len();
            Ok(out(json!({ "investigations": v }), Some(n)))
        }
        GET => {
            let id = arg(args, "id").ok_or_else(|| anyhow!("manca «id»"))?;
            let i = super::investigate::get(state, id).await.map_err(|_| anyhow!("indagine inesistente: cercala con investigation_list"))?;
            if i.server_id != session.server_id {
                bail!("l'indagine non è di questo server");
            }
            let m = crate::mcp::mask::free_text;
            let events: Vec<Value> = i.events.iter().map(|e| json!({ "at": e.at, "text": m(&e.text) })).collect();
            Ok(out(
                json!({
                    "id": i.id, "title": m(&i.title), "status": i.status, "created": i.created, "by": i.by,
                    "report": m(&i.sent_text), "outcome": m(&i.outcome), "reply": m(&i.reply), "replyTone": super::investigate::tone(&i.tone), "screenshots": i.images.len(), "history": events,
                }),
                None,
            ))
        }
        _ => bail!("strumento sconosciuto: {name}"),
    }
}
