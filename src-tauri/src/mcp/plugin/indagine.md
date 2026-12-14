---
name: indagine
description: Investigate a problem on a customer server through Skipper (read-only) and hand the findings over to the user.
argument-hint: "<server> <cosa succede>"
---

Investigate this problem on a customer server with Skipper: $ARGUMENTS

1. `servers` to find the server and its resources (ask the user if the server is unclear). `investigation_list` on that server shows the customer investigations already in Skipper: one open on this problem, or similar past cases (`investigation_get` reads one). `investigation_search` (then `investigation_read`) looks for similar cases solved on every server, `helpdesk_requests` in the customers' mails of the last year: other customers' cases are for your analysis only, never quote them to this customer.
2. Look for the cause with the read-only tools: `laravel_errors` and `logs_search` around the time of the problem, `laravel_failed_jobs`, `host_status`, `docker_status`, `health_history`, `git_log` (a recent deploy?), and selective `db_query` reads on the data involved.
3. If the code of the app is in the current project, connect what you found to the code.
4. Answer in Italian: what happens, the evidence (times, counts, the error), the likely cause, what to do.
5. Hand over the fixes that need the user: `open_query` for a data fix (written, not run), `type_command` for a command on the server, or `start_investigation` to continue in Skipper.
6. If you worked on an investigation already in Skipper: findings with `investigation_note` and, when it is over or the user asks, `investigation_close` with the outcome (cause, evidence, what was fixed or is left) and, in `reply`, a draft reply to the customer in Italian, plain, in the formality of `replyTone` from `investigation_get` (lei, tu or voi).
