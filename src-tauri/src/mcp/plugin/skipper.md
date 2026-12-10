---
name: skipper
description: Use Skipper, the user's app for customer servers (SinLog and others), databases, terminals, notes and texts. Use it for questions about Skipper itself (how to do something, whether a function exists, how it works), for reading customer servers (production data, Laravel errors, failed jobs, logs, disks, deployed commits, Node-RED flows) and to hand queries, commands or texts over to the user inside Skipper.
---

# Skipper

Skipper runs on this Mac and its MCP server is available as tools of the `skipper` server. It works only while Skipper is open. If those tools are not in this session (a session started by Skipper itself has its own), ignore this skill.

Which tools exist depends on what the user allowed in Skipper: the manual, the servers' reads, the Notes and handing things over are always there; «what is open», proposals and procedures only when switched on.

## Questions about Skipper
- «come si fa…», «c'è un modo per…», «dove trovo…», «come funziona…» in Skipper: `manual_search` with a few Italian keywords, then `manual_read` on the best section. Answer from the manual, naming the menu, button or shortcut; do not guess features that are not in the manual.

## Customer servers
- `servers` first: names, workspace, production flag, resources. Only servers where the user allowed agents are listed.
- Reads (`db_query`, `db_schema`, `laravel_errors`, `laravel_failed_jobs`, `logs_search`, `host_status`, `docker_status`, `git_log`, `health_history`…) need `server`.
- Most servers are production: selective queries (WHERE, LIMIT, time ranges). Personal data comes back masked (•••): never try to unmask it or look for credentials.
- When working on an app's code, use these to check the real data or the real errors behind a bug.

## Node-RED
- Node-RED resources of a server (kind «Node-RED» in `servers`): `nodered_flows` (tabs and subflows), `nodered_flow` (the nodes of one, or `ids`), `nodered_nodes` (installed node types), `nodered_debug` (what the debug nodes print, node errors and status, the last lines of Node-RED's log), `nodered_context` (global/flow/node context variables), `nodered_node_help` (help, properties with defaults, outputs and usable config nodes of a node type, palette modules included).
- To change flows (if `propose_nodered` is available): send only the nodes you add or change, whole and with their ids (`z`, `wires`, `x`/`y` kept); delete with `remove`. Read `nodered_node_help` for every type you use (one `wires` array per output, config nodes by id), and try the change with `nodered_check`: a type that is not installed, wires to missing nodes or repeated ids refuse the proposal. The user approves the deploy in Skipper, which saves a copy first. Never send `credentials`: passwords are set in the editor.
- A resource marked «Node-RED di prova» (a test instance, never production): `propose_nodered` and `nodered_inject` act at once, without approval. Build and try flows there.
- Flow tests: write a suite of cases (message into a node, expected messages out of others, patterns with $-operators) with `nodered_test_save`, run it with `nodered_test_run` (on a temporary isolated copy of the flow; approval outside a «Node-RED di prova», never in production), fix and run again until it passes; `nodered_tests` lists the suites with their last result. Cover typical and edge cases, one behaviour per case.
- A flow in production: copy it with `nodered_copy_flow` to a «Node-RED di prova» (no approval there), change and test it there, then propose the same change on the original.
- A missing or outdated module (see `nodered_nodes`, with the latest versions): `propose_nodered_module` installs or updates it after the user's approval; an update is used after Node-RED restarts.
- To check a change: `nodered_inject` starts an inject node (the user approves it), then `nodered_debug` shows what happened. Skipper listens to Node-RED only while the resource is open: older messages are not known.

## Changes (if `propose_sql`… are available)
- `propose_sql` (INSERT/UPDATE/DELETE with WHERE), `propose_redis`, `propose_file` (files of the app on the server), `propose_api`, `propose_nodered`: each waits for the user's approval in Skipper, with a preview, and returns what happened. Give a clear reason. There is no shell.
- New tunnels (`propose_tunnel`: a device's port in the customer's network as the server sees it, like a line of socat's tunnels.conf) and new resources (`propose_resource`: database, Redis, MQTT, VNC or RDP screen, Node-RED) on any server saved in Skipper, also one without the agents' access. Pick the server that really reaches the device (a cloud VM often doesn't see the customer's LAN: a local gateway does). Only additions; never pass passwords: the user types them in the dialog. A server that isn't in Skipper yet is added by the user.

## Procedures (if `procedure_list`… are available)
- To create users, machines and the like on a server through Skipper's procedures (often from a file the user gives you): `procedure_list`, `procedure_describe` (the params and the values the server allows), `procedure_check` (dry run), then `procedure_submit`. The batch waits for ONE approval in Skipper and runs there. Never invent values: ask the user when something is missing. Never give passwords: Skipper generates them, and the texts for the customer stay in Skipper.

## What the user has open (if `current_context`… are available)
- «questo», «l'errore che vedo», «quello che ho aperto»: `current_context`.
- A terminal's last lines: `terminals_list`, then `terminal_read`. The Testi: `texts_list`, then `text_read` (also unsaved changes).

## Handing over to the user
Commands never run on the servers from here. When the user must run something, prepare it in Skipper instead of only writing it in the answer:
- `open_query`: SQL written in a new query tab of a database resource, not run.
- `type_command`: one command typed in a new terminal of a server, or of «Questo Mac», without Enter.
- `open_text`: a text (script, list, draft) in Skipper's Testi, unsaved.
- `open_view`: a table, the server's Panoramica, Host, files, API.
- `start_investigation`: the «Nuova indagine» dialog filled with what you found.

Say in the answer what you opened, so the user knows where to look.

## Investigations
- The customer investigations in Skipper: `investigation_list` (per server; similar past cases too), `investigation_get`.
- On one the user is working on: findings with `investigation_note`, and `investigation_close` with the outcome when it is over or the user asks («chiudi l'indagine»). Never tell the user to close it by hand: you can.

## Notes
- `note_write` when the user asks to note something, write down to-dos or be reminded (it never deletes); `notes_search` / `note_read` to find notes.
