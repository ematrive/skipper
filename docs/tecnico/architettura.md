# Architettura

Skipper è un'app desktop **Tauri 2**: un backend Rust che parla con server, database e servizi, e un'interfaccia React 19 (TypeScript, Tailwind v4) dentro la webview di sistema. L'interfaccia non apre connessioni di rete: tutto passa per i comandi Tauri (`invoke`, circa 420 registrati in `generate_handler!` di `lib.rs`; `pnpm test` controlla che ogni `invoke` del frontend chiami un comando registrato).

```
┌──────────────── webview (React) ─────────────────┐
│ features/servers · sql · redis · files ·          │
│ terminal · sinlog · agents · …                    │
│ lib/api.ts e *Api (invoke)                        │
└───────────────┬───────────────────────────────────┘
                │ comandi Tauri + Channel (stream, avanzamento)
┌───────────────▼──────────── Rust ─────────────────┐
│ commands.rs → manager.rs (AppState)               │
│   drivers/  (sqlx, tiberius, oracledb, redis-rs,  │
│              rumqttc, InfluxDB via HTTP)          │
│   sinlog/   (host, Docker, log, code, monitor)    │
│   files/ · term.rs · api/ · mcp/ · procedures/    │
│   ssh/      (pool di sessioni russh + tunnel)     │
│   mcp/  (agenti, chat, dashboard)  worklog/ news/ │
│   oauth.rs · recipe_js.rs (QuickJS) · windows.rs  │
│   secrets.rs + vault.rs   store.rs (SQLite)       │
└───────────────┬───────────────────────────────────┘
                │ SSH (NetBird) → 127.0.0.1:porta sul server
          database e servizi del cliente
```

## Backend (`src-tauri/src`)

| Modulo | Ruolo |
|---|---|
| `main.rs`, `lib.rs` | `main.rs` chiama solo `connector_lib::run()`. `lib.rs`: prima dello `Store` `diaglog`, `windows::init` (finestre da riaprire), `vault::init` e `backup::apply_pending`; poi plugin (opener con `open_js_links_on_click(false)`, dialog, drag, notification, clipboard), `SshPool` (chiusura delle sessioni inattive da 10 minuti), barra dei menu di macOS (`appmenu::build`) e i lavori in background: `monitor`, `menubar`, avvisi delle dashboard (`mcp::board_alerts`), `netquality`, `claudeusage`, promemoria delle `notes`, `netwatch`, `gcal`, PATH di login, «Accesso da Claude Code», `lockwatch`, clic nelle pagine web, `passwords::init`. `on_window_event` gestisce le finestre secondarie (`windows.rs`); chiudere la principale la nasconde. Registra i comandi |
| `commands.rs` | Tutti i `#[tauri::command]`. `spawn_job` avvia le operazioni lunghe |
| `manager.rs` | `AppState`: store, pool SSH, connessioni aperte (`Arc<OpenConnection>` in cache), job. `resolve_secrets` usa le password digitate o quelle del Portachiavi |
| `model.rs` | `DbKind`, `SshAuth` (Agent, Key, Password), `ConnectionConfig` (**senza segreti**), `SecretsInput` (`None` = mantieni, `""` = rimuovi) |
| `error.rs` | `AppError` con `kind`: `hostKeyUnknown`, `hostKeyChanged`, `other` |
| `nodered_copy.rs` | Copia di un tab su un «Node-RED di prova»: `plan` (funzione pura: tab, subflow annidati, chiusura dei nodi di configurazione referenziati; riuso per id o tipo+nome con rimappatura, copia senza `credentials`; `remove` dei nodi dei contenitori copiati che la sorgente non ha più), `prepare` (merge, catalogo della destinazione: moduli mancanti nominati con la versione della sorgente, `check`), `copy` (copia dei flussi della destinazione, deploy), `targets`; comandi `nodered_copy_options`/`nodered_copy_flow` |
| `nodered_test.rs` | Test dei flussi Node-RED: suite in `nodered_tests:<id>`, `build` del tab temporaneo (id nuovi, `links`/`scope` rimappati, gruppi tolti, nodi da/verso l'esterno spenti o stub, nodi `CAPTURE` dove si aspettano messaggi), `run` (`POST /flow`, inject con `__user_inject_props__`, messaggi presi da `Live::take_captures`, `DELETE /flow`), `matches` per i pattern |
| `nodered_help.rs` | Cosa è un tipo di nodo Node-RED, dall'HTML del suo set (`GET /nodes/<set>`, `text/html`): aiuto in testo (`help_text`), definizione di `registerType` letta come JavaScript a parentesi (stringhe, commenti e regex saltati: `register_info`), `catalog` dei tipi installati |
| `nodered.rs` | Risorse Node-RED: copie dei flussi (anche dei deploy dall'editor, `watch` + `nodered_last:<id>`), servizio sul server, moduli della palette (`modules`, `install`) |
| `npm.rs` | Ultima versione di un pacchetto sul registro npm (cache di un'ora) e confronto delle versioni: agenti sui server, moduli di Node-RED |
| `store.rs` | SQLite in `app_data_dir()/connector.db`: server e risorse (JSON, senza segreti), cronologia query (1000 per connessione), query salvate, impostazioni, profili di copia, pagine web, comandi rapidi, note e testi (`text_buffers`), campioni del monitoraggio, registro e snapshot di produzione, indagini (anche `investigation_images`), API (`api_history`), procedure (`runbooks`, `procedure_drafts`, esecuzioni), password (`logins`), notizie (`news_categories`, `news_items`, `news_digests`), elementi MQTT, versioni precedenti dei file remoti (`file_history`), chiamate ai server MCP dell'utente (`mcp_calls`, 90 giorni), connessioni di rete (`netconn`, 30 giorni) e qualità della rete (`netquality`, 24 ore). Dashboard personali, box, stato degli avvisi, ore lavorate e memoria dell'Assistente sono chiavi della tabella `settings` (`boards`, `mcp_saved_calls`, `board_alerts.state`, `worklog`, `worklog_done`, `assistant_memory`) |
| `migrate.rs` | Migrazione una tantum da «un tunnel per connessione» (≤ 1.4) a server con risorse |
| `secrets.rs` | Segreti per account (`{id}:db`, `{id}:ssh`, `{id}:sudo`…), con cache in memoria; li conserva `vault.rs` (un file cifrato, chiave unica nel Portachiavi), migrando i vecchi elementi del Portachiavi alla prima lettura |
| `jobs.rs` | `JobEvent` (Progress, Done, Failed), token di annullamento per job, avanzamento limitato a circa 4 eventi al secondo |
| `git.rs` | Pannello Git di File e Terminale: stato (porcelain v2, `GIT_OPTIONAL_LOCKS=0`, bassa priorità), testi per le differenze, storia, rami, stash, blame; azioni costruite da `GitAction` (mai stringhe dal frontend, `--` prima dei percorsi, nomi validati). Repo di altri utenti letti solo con `safe.directory` dopo il consenso. `exec_on` esegue in locale (`localenv::run_full`) o via SSH |
| `ssh/mod.rs` | `SshPool` (una sessione per destinazione, si ricollega da sola, keepalive 20 s, chiusa dopo 10 minuti senza uso se nessuno la tiene), `Tunnel` locale su `127.0.0.1:0`, verifica delle chiavi host su `~/.ssh/known_hosts` |
| `vault.rs` | «Cassaforte»: tutti i segreti in un file cifrato (AES-256-GCM) con la chiave nel Portachiavi |
| `auth.rs`, `lockwatch.rs` | Touch ID chiesto dal backend; blocco della finestra all'avvio e quando lo schermo del Mac si blocca |
| `redact.rs` | Maschera le credenziali nel testo SQL prima di salvarlo (cronologia, errori) |
| `http.rs` | Il client `reqwest` condiviso per le richieste di Skipper a Internet (notifiche, Google, OAuth, stato di Claude, icone), con il timeout su ogni richiesta. Il client API (`api/mod.rs`) ne costruisce uno suo per richiesta (redirect gestiti a mano, TLS dell'ambiente) |
| `diaglog.rs` | Log di diagnostica (Impostazioni › Diagnostica), spenti di partenza: `skipper.log` nella cartella dei log (Skipper da `debug`, librerie da `warn`, rotazione a 5 MB), esportabile in ~/Downloads; ogni riga passa da `redact::redact_secrets` e gli indirizzi tengono i nomi dei parametri ma non i valori |
| `oauth.rs` | OAuth 2 con loopback e PKCE, comune a Google (`google.rs`) e agli ambienti della raccolta API personale (`authorization_code` o `client_credentials`): client secret e refresh token nella cassaforte (`<env>:oauth:client_secret`, `<env>:oauth:refresh`), access token solo in memoria; il token è la variabile segreta `{{oauth_token}}`, legata all'host confermato dall'utente; se cambiano gli indirizzi del provider o l'host il login si rifà |
| `appmenu.rs` | Barra dei menu di macOS (Skipper · File · Modifica · Vista · Vai · Finestra · Aiuto): scorciatoie solo per i tasti che Skipper usa ovunque, senza «Chiudi finestra ⌘W» perché ⌘W arrivi alla pagina; ogni voce va alla finestra davanti come `menu:action`, tranne «Nuova finestra» |
| `windows.rs` | Più finestre (⌘⇧N): ognuna è l'app intera (`main`, `main-2`…) con un solo backend; la principale tiene i lavori in background; terminali e sessioni SQL registrati per finestra e chiusi con lei; posizioni e finestre aperte in `windows.json` per «Come alla chiusura»; id passato alla pagina in `window.__SKIPPER_WINDOW__` |
| `texts_owner.rs` | I Testi stanno in una finestra alla volta: il backend sa chi li ha e rifiuta i salvataggi delle altre; passaggio ordinato `texts_claim` → `texts:release` → `texts_released` → `texts:owner` |
| `recipe_js.rs` | JavaScript dei box (trasformazioni delle ricette per l'interfaccia con `recipe_transform`, avvisi delle dashboard in background) in un QuickJS (`rquickjs`) nuovo a ogni esecuzione: nessun I/O (niente fetch, file, timer), 32 MB di memoria, 3 s di tempo |

### Server, file e terminale

| Modulo | Ruolo |
|---|---|
| `term.rs` | Terminali: pty + shell di login sulla sessione SSH del pool (che il terminale tiene viva finché è aperto) o in locale |
| `files/` | File remoti e trasferimenti: `sftp.rs` (due canali, metadati e dati), `s3.rs` (SigV4 su reqwest), `local.rs` (Questo Mac), `macos.rs` (azioni del Finder sui file del Mac: Apri con via `NSWorkspace` con le icone in PNG, `open -R`, `qlmanage -p`, Duplica con `cp -c`, Comprimi con `ditto`/`zip`), `ops.rs` (azioni fatte sul server stesso, comandi `fs_copy`, `fs_dir_size`, `fs_compress`, `fs_extract`: con una shell `cp`, `du`, `tar`, `zip`/`unzip`, senza, copia e dimensione via SFTP; su S3 copia di oggetti), `transfer.rs` (upload/download come job) |
| `tunnels.rs` | Tunnel di un server verso i device della rete del cliente (RDP, Node-RED, pannelli web) |
| `projects.rs` | «Multitasking» (personale; «Progetti» durante lo sviluppo, i nomi nel codice sono rimasti `projects`): elenco dei progetti nell'impostazione `projects` (nome, tipo, cartella sul server di sviluppo, server, in corso o no; finché manca si legge `clients`, il nome di prima; il tipo `core`, che all'inizio era a sé, si legge come `libreria`); `projects_status` esegue un solo script SSH sul server di sviluppo e ne legge le sezioni `@@TMUX` (`list-panes -a`), `@@PS`, `@@CLAUDE` (processi `claude`: cartella, ultima scrittura del jsonl in `~/.claude/projects`, e da `~/.claude/sessions/<pid>.json` l'identificativo `jobId` e il nome della sessione), `@@CPU1` e `@@CPU2` (tick di CPU di ogni Claude Code, a tre secondi di distanza: la differenza dice se sta lavorando anche quando non scrive nel jsonl), `@@REPO` (`pwd -P`, branch, `git status` contato). Ogni Claude Code è assegnato alla sessione tmux risalendo i `ppid` fino al pid di un pane; `projects_claude_stop` chiude un Claude Code fuori da tmux (controlla sul server che il pid sia ancora un Claude Code, poi `claude stop <jobId>` per una sessione in background, `kill -TERM` per le altre); `projects_repos` elenca i repository sotto `~/projects`; per i «Prompt» `projects_files` (`git ls-files`, al massimo 20.000), `projects_brief` (branch, `git status --short`, ultimi commit, `CLAUDE.md` fino a 20 KB) `projects_active_pane` (`tmux display-message -t =<sessione>:` con `pane_current_command` e `pane_in_mode`, letto subito prima di incollare), `projects_symbols` (definizioni da `git grep -nIE`, lette con le regex di `parse_symbols`, al massimo 30.000) e `projects_append_claude_md` (righe `- regola` in fondo a `CLAUDE.md`, sotto `## Regole`, mandate in base64) |
| `localenv.rs` | Ambiente dell'utente per il terminale e i comandi locali (PATH della shell di login) |
| `api/` | Client HTTP di un server (come Insomnia): cartelle, richieste, ambienti; `health.rs` usa le richieste salvate come controlli del monitor; `share.rs` le fa viaggiare con il server condiviso |
| `api/strict.rs` | Regole della raccolta API personale («Questo Mac → API») usata da box e chat: solo GET/HEAD senza body, da questo Mac, TLS verificato; ogni variabile segreta (anche `{{oauth_token}}`) legata a un host confermato; credenziali solo da variabili segrete; redirect solo sullo stesso sito; primo accesso a un host nuovo con conferma (`allowed_hosts`); segreti mascherati con `••••` nelle risposte; date `{{oggi}}`, `{{ieri}}`, `{{lunedi}}`, `{{inizio_mese}}` |
| `procedures/` | Procedure: operazioni standard in TOML versionate in un repository git, eseguite passo per passo (`run.rs`), anche da un agente. `template.rs`: segnaposto `{{ path \| filtro:arg }}`; nei comandi ogni valore diventa una sola parola quotata, quindi non aggiunge opzioni o comandi |
| `team/` | Server condivisi con il team in un archivio cifrato su un server comune: `sync.rs` (un file per server, scrittura con `base_rev` per non sovrascrivere un collega, merge solo dopo un pull riuscito), `crypto.rs` (Argon2id dalla passphrase, AES-256-GCM per file, `team.json` per verificarla), aggiornamenti, modalità brave, `repo.rs` scrive anche `req/` (richieste da helpdesk, vedi `helpdesk.rs`), `investigations.rs` (indagini dei server condivisi in `inv/<id>.json` con CAS e gli screenshot in `inv/<id>/<n>.json`, scaricati alla prima apertura; senza testo originale né thread Gmail; il più recente vince per i campi, la storia si unisce; pubblicate al salvataggio, all'avvio di un agente, alla chiusura, le altre a `team_sync`) |

### Monitoraggio e notifiche

| Modulo | Ruolo |
|---|---|
| `monitor.rs` | Controlli in background delle risorse monitorate: cambi di stato confermati da due controlli, notifiche, icona della barra dei menu, manutenzioni, campioni per grafici e heatmap |
| `notify/` | Notifiche di macOS e, se questo Mac pubblica, ntfy (`ntfy.rs`) e Google Chat (`gchat.rs`); `netbird.rs` legge lo stato dei peer dall'API di NetBird |
| `gcal.rs`, `google.rs` | Account Google: Gmail in sola lettura per le indagini, calendario delle manutenzioni e impegni della Home |
| `mailclean.rs` | Mail ripulita prima dell'indagine: dopo le regole di `google.rs` (`clean_mail_text` per avvisi legali, con due indizi o uno inequivocabile, e rumore; `image_size`/`small_image` per le icone; sha256 per i doppioni, segnati `repeated` per Claude), `mail_clean` manda a Claude (`AiTask::MailClean`, `ai::ask_text_with_images` in stream-json) messaggi a righe numerate e immagini; Claude dice dove inizia la firma e quali immagini scartare, `apply` taglia solo righe intere (almeno 2 restano) |
| `helpdesk.rs` | Richieste da helpdesk: ciclo di 2 minuti (`deliveredto:`/`list:`/`to:`/`cc:` del gruppo, `newer_than:2d`), id della richiesta = UUID dal sha256 del primo Message-ID della conversazione (uguale in ogni casella), classifica con `AiTask::MailTriage` solo se non è già in `req/<id>.json` del team (scritto con `Expect::Absent`: vince il primo Mac), presa e altri cambi con CAS sulla revisione letta (`change`), risposte del cliente contate per Message-ID. Seguiti in altre conversazioni (`find_request`): radici unite in `roots`, oppure, per una mail che aprirebbe una richiesta, stessa `thread_key` di Outlook o stesso mittente (`from_key`, sha256 dell'indirizzo) con `same_subject` negli ultimi 7 giorni; «Unisci a…» è `merge` (la destinazione prende mail, radici e chiavi, l'altra diventa `unita` con `merged_into`). `google::gmail_thread` riceve con `more` le altre conversazioni della richiesta per l'indagine. `ingest` riceve le mail e il classificatore per i test (`tests/team.rs`). Senza team resta in `settings` (`helpdesk.requests`) |

### Questo Mac e barra dei menu

| Modulo | Ruolo |
|---|---|
| `menubar.rs`, `menubar_panel.rs`, `sysmon.rs` | Widget della barra dei menu (CPU, memoria, rete, disco, batteria, Claude), il loro pannello e i numeri letti dal sistema |
| `netwatch.rs`, `netblock.rs` | Connessioni di rete di ogni app e regole di blocco |
| `netprobe.rs`, `netquality.rs` | Numeri extra del pannello Rete (letti solo a pannello aperto) e qualità della rete in background (spenta di partenza) |
| `claudeusage.rs` | Widget Claude: limiti dell'abbonamento letti da Claude Code e stato dei servizi Anthropic |
| `claude_sessions.rs` | Sessioni di Claude Code del Mac viste dagli hook del plugin (`POST /hook`): mappa in memoria `session_id → Session` (cartella, branch da `.git/HEAD`, titolo, stato, catena dei processi per trovare la linguetta), evento `claude-sessions`, conteggio «in attesa» per il widget Claude; su `PreToolUse` di Bash passa a `mcp/prodguard.rs` |
| `webpages.rs` | Pagine web tenute a portata di mano, ognuna nella sua webview dentro la finestra |
| `passwords.rs`, `notes.rs` | Password dell'utente e Note (Markdown, attività, verbali). `save_note_by` controlla la revisione: `updated_at` (in millisecondi) è la base della modifica. Scrive in confronto-e-scambio (`UPDATE … WHERE updated_at = letto`) ed emette `notes:changed` `{id, from: finestra}` |
| `versions.rs` | Versioni di Note e Testi e cestino, tabella `versions` con testo intero. `reason_for` decide quando salvare, `prune` applica la scala (24 h tutte, poi giornaliere 30 giorni e settimanali 6 mesi, 50 per elemento, 50 MB in tutto, cestino 30 giorni) |
| `backup.rs` | Backup e migrazione su un altro Mac in un unico file cifrato |
| `serial.rs` | Seriale di Questo Mac: porte del Mac (crate `serial2`, solo `cu.*` su macOS; il nome dice l'adattatore) o server seriali di rete in TCP grezzo (`host:porta`). Una mappa `id scheda → Handle` in `AppState.serial`, un thread lettore per porta (timeout di 200 ms per vedere la chiusura). Ogni blocco letto o scritto ha ora e direzione e va al `Channel<SerialEvent>` della finestra, a un `Ring` da 1 MB (per `serial_read`) e al log se attivo. Break, DTR, RTS e linee del modem solo sugli adattatori. Profili come JSON nella chiave `serial.profiles` delle impostazioni |

### Agenti e Assistente

| Modulo | Ruolo |
|---|---|
| `ai.rs` | Assistente con Claude Code installato sul Mac: risposte one-shot (`claude -p`, senza tool; `ask_text` per i lavori del backend senza finestra, come lo specchietto del mattino) e chat (`chat_start`/`chat_send`/`chat_stop`/`chat_end`: stream-json, solo i tool MCP di Skipper e dei server MCP dell'utente, `--permission-prompt-tool` di Skipper, cartella 0700 propria, nessuna impostazione o cronologia dell'utente) |
| `ai_memory.rs` | Memoria dell'Assistente: regole in Markdown, generali e per server MCP, nel brief di ogni chat; cambia con il tool `memory_update`; salvata nelle impostazioni (quindi nei backup) |
| `worklog/` | Ore lavorate: `collect.rs` legge le sessioni di Claude Code (`~/.claude/projects/*.jsonl`) sui server (script python3 via SSH, viaggia solo il riassunto) e sul Mac; `compute.rs` (puro, testato) ricava ore per giorno e progetto; `tool.rs` dà i tool `worklog_hours` e `worklog_mark_registered` (Claude registra sul tracker, Skipper conta); `reminder.rs` è il riepilogo a fine giornata (ogni minuto, una volta al giorno dopo l'ultima fascia, evento `worklog:reminder`, «Rimanda» con `worklog_reminder_snooze`) |
| `news/` | Notizie: `catalog.json` (categorie pronte con i feed, incluso nel binario); `fetch.rs` (GET solo verso indirizzi pubblici: DNS risolto a mano e fissato con `resolve_to_addrs`, redirect seguiti a mano e ricontrollati, tetti di dimensione); `parse.rs` (RSS 2.0, RSS 1.0/RDF, Atom con quick-xml, pulizia di HTML, entità e code degli abstract, date RFC 3339/2822 e italiane); `mod.rs` (categorie in `news_categories`, lettura con mutex e freschezza di 10 minuti, 4 feed in parallelo, doppioni per URL normalizzato e per titolo simile in «anche su», 30 giorni con le salvate che restano, specchietti, esportazione; testo dell'articolo per il lettore: con `dom_query` toglie i nodi con class/id di disturbo (newsletter, share, cookie, consent…) e footer/nav/aside, poi `dom_smoothie` (Readability) trova l'articolo, convertito in markdown semplice; se resta troppo poco, `<article>`/`<main>` della stessa pagina ripulita; infine via le righe corte tipiche dei siti e i doppioni); `clean.rs` («Ripulisci con Claude»: blocchi numerati, Claude risponde solo con i numeri da togliere, risultato in `news_articles` per 30 giorni); `Filter` con periodo dalla mezzanotte locale (`period_start`), `min_relevance` e `source`, e `news_sources` per il menu delle testate; `rank.rs` (punteggi di rilevanza di Claude, `news_items.relevance`, azzerati quando cambiano gli interessi; «Per rilevanza» ordina giorno per giorno, data locale, e il punteggio 0 esce da «Da leggere» e dai conteggi, `IN_INTERESTS`; la pagina in quell'ordine chiede da sola la valutazione delle nuove); `watch.rs` (giro ogni minuto: lettura di tutte le fonti ogni 30 minuti, specchietto del mattino una volta al giorno, evento `news:changed` con i numeri per la barra laterale e `news:morning`); `digest_context` prepara il testo dello specchietto per la pagina e per il mattino; `tool.rs` dà `news_read` e `news_categories` |
| `mcp/` | Server MCP di Skipper (HTTP su 127.0.0.1 del Mac, un token per sessione). Lo usano gli agenti sul server (raggiunto con `ssh -R`), la chat dell'Assistente, la flotta e «Accesso da Claude Code». Dettaglio nella tabella sotto |

#### `mcp/`

| File | Ruolo |
|---|---|
| `mod.rs` | Server MCP (streamable HTTP) su 127.0.0.1 del Mac, porta aperta sul server con `ssh -R`, un bearer token per sessione legato a un server. Sulla porta di «Accesso da Claude Code» c'è anche `POST /hook` (gli hook del plugin, stessi controlli e token di `/mcp`) |
| `tools.rs` | Strumenti in sola lettura sulle risorse del server dell'agente |
| `files.rs` | File dell'app durante una sessione: modifiche proposte (`propose_file`, scritte da Skipper dopo l'approvazione, con backup) e file cambiati dall'inizio (git), con la via per tornare indietro |
| `api.rs` | Richieste API salvate del server: GET, HEAD e OPTIONS dirette, gli altri metodi con `propose_api`; Skipper risolve le variabili, l'agente vede `{{token}}` e la risposta mascherata |
| `secrets.rs` | File con password e token che un agente non deve leggere né cambiare, per tipo di progetto (regole contro gli incidenti, non una garanzia) |
| `shell.rs` | Modalità brave: `shell_exec` sulla sessione SSH di Skipper, senza stdin né tty, con un tempo massimo; i comandi semplici in lettura partono subito, gli altri chiedono |
| `readonly.rs` | Controllo dell'SQL di un agente (comodità e traccia, non barriera): un solo statement di lettura, su MySQL/Postgres anche in transazione READ ONLY; nelle proposte solo INSERT/UPDATE/DELETE (con WHERE), mai DDL, grant o procedure |
| `mask.rs` | Dati personali mascherati prima che arrivino all'agente: per nome di colonna o chiave JSON, più email, telefoni, codici fiscali e IBAN nel testo; previene incidenti, non è una barriera |
| `nodered.rs` | Node-RED per gli agenti: `nodered_flows`, `nodered_flow` (mai tagliato: troppo grande diventa un elenco da leggere per `ids`), `nodered_nodes`, `nodered_debug` (dallo stato di `/comms` + log del servizio via SSH), `nodered_context`, `nodered_node_help`, `nodered_check` (lo stesso `prepare` di `propose_nodered`: merge, `place_new`, `check`), `nodered_tests`; `nodered_test_save`/`_delete`/`_run` stanno con le proposte (Claude Code li ha con «Propone modifiche»; l'esecuzione chiede l'approvazione fuori da un Node-RED di prova); `nodered_inject` e `propose_nodered_module` (proposte `nodered_action`); `nodered_copy_flow` (con le proposte, mai con approvazione: la destinazione, cercata per nome tra tutte le risorse, deve essere di prova, fuori produzione, su qualunque server); `propose_nodered` pubblica esattamente l'anteprima approvata (stesso `rev`) dopo aver salvato una copia (`src/nodered.rs`); i valori mascherati rimandati uguali riprendono quelli veri |
| `propose.rs` | Modifiche proposte (SQL, Redis, file, API che scrivono, comandi, segreti): niente si scrive finché l'utente non approva; anteprima in sola lettura; una transazione; file con backup, tutti o nessuno |
| `hosttools.rs` | Stato dell'host, log, Docker, storia git, storia del monitor, indagini del server (`investigation_list`/`_get`, in lettura anche per flotta, Assistente e Claude Code esterno); tutto in lettura tranne `investigation_note`, `investigation_close` e `investigation_resume` (solo sessioni di un agente), che scrivono solo in Skipper |
| `launch.rs` | Avvio di un agente (OpenCode, Codex, Claude Code) sul server con l'MCP di Skipper per quella sessione: token in un file 600 sotto `~/.cache/skipper` scritto via stdin, permessi dell'agente, `sudo -u`, file rimossi a fine sessione |
| `investigate.rs`, `report.rs` | Indagini (segnalazione con email e screenshot mascherati → brief per l'agente); rapporto d'intervento della modalità brave dal registro di produzione |
| `brave.rs` | Modalità brave: sudo senza password per un tempo limitato, con la regola `/etc/sudoers.d/90-connector-brave` controllata da `visudo -cf` (vedi [Note](note.md#trappole-note)) |
| `fleet.rs` | Agente su tutti i server: Claude Code sul Mac in sola lettura sui server con agenti consentiti; niente shell, proposte o scritture. Per «Accesso da Claude Code» (`external`) aggiunge i tool di `external_tools.rs` e, con «Propone modifiche», le proposte (`propose::run` sul figlio del server); mai `shell_exec`. Le impostazioni (`external_tools::Allowed`) si rileggono a ogni `tools/list` e chiamata |
| `external.rs` | «Accesso da Claude Code»: i tool in lettura della flotta più quelli di `external_tools.rs` per qualsiasi Claude Code del Mac, porta fissa su 127.0.0.1, token nella cassaforte, spento di partenza; rifiuta `Origin` e `Host` diversi da 127.0.0.1/localhost (DNS rebinding). Installa il plugin (`external_register`), gli passa porta e token (`plugin_configure`) e lo aggiorna all'avvio di una versione nuova (`plugin_refresh`) |
| `external_tools.rs` | Tool solo di «Accesso da Claude Code»: con «Procedure» i quattro tool di `procedures/agent.rs` con `server`, su una `ProcSession` per server (`esterno-proc-<id>`, chiuse con l'endpoint); manuale, Note, `open_view`/`open_query`/`type_command`/`start_investigation` (logica condivisa con `assistant.rs`, `ui_action`) e `open_text`; `investigation_note`/`investigation_close` su un'indagine indicata per id; «Questo Mac» solo per un comando senza Invio, il terminale e i file. Le azioni vanno al frontend con l'evento `external` (finestra principale in primo piano, `listenExternal` in `chatStore.ts`) |
| `uiquery.rs` | Domande del backend alla finestra principale con risposta (evento `uiQuery`, comando `ui_answer`, 5 s): cosa è aperto, righe dei terminali (registro `features/terminal/openTerminals.ts`), Testi come nell'editor (`features/texts/textsShown.ts`). Risponde `features/ai/claudeContext.ts`; `external_tools.rs` maschera il testo (`sinlog::logs::mask`) |
| `plugin.rs` | Il plugin `skipper` per Claude Code: marketplace locale in `app_data_dir()/claude-plugin` con `.mcp.json` (porta e token dalle opzioni del plugin), le skill in `mcp/plugin/*.md` e gli hook (`hooks/hooks.json` + `mcp/plugin/hook.sh`): eventi della sessione in background (`async`), `PreToolUse` di Bash sincrono. Lo script manda lo stdin a `POST /hook` con il token nella configurazione di curl (mai sulla riga di comando), il pid del padre e la sessione tmux; se Skipper non risponde non stampa niente |
| `prodguard.rs` | Controllo dei comandi di produzione: estrae gli host di `ssh`/`scp`/`rsync`/`sftp` da un comando Bash (puro, testato), risolve gli alias con `ssh -G`, li confronta con i server `production`; una proposta `prodguard` (`propose::wait_for`, 9 minuti, meno dell'attesa dell'hook) diventa `allow`/`deny`/`ask` per Claude Code e una riga del registro produzione |
| `setup.rs` | Solo per «Accesso da Claude Code» con «Propone modifiche»: `propose_tunnel` e `propose_resource` aggiungono tunnel e risorse a qualsiasi server salvato (anche senza agenti: niente si legge dal server). Proposte `tunnel` / `resource` senza sessione sul server (`esterno-setup`); approvate, salvano con lo stesso codice dei form (`commands::save_tunnels`, `commands::save_resource`, quindi anche per il team) ed emettono `servers:changed` (l'interfaccia ricarica le liste). La password della risorsa arriva dal dialogo (`Decision.secret`), mai dall'agente. Solo aggiunte |
| `serial_tools.rs` | Claude Code e la Seriale: `serial_list` e `serial_read` (dal `Ring` del backend, mascherati) con «Vede cosa hai aperto»; `serial_send` con «Propone modifiche», una proposta `serial` (testo con i caratteri di controllo visibili, byte in hex) che scrive solo se approvata e restituisce la risposta del dispositivo di 1,5 s |
| `assistant.rs` | Sessione MCP della chat: server con agenti consentiti, gli altri dopo `request_access`; modifiche come proposte; manuale, Note, `memory_update`, `open_text` (Testi di Questo Mac, condiviso con `external_tools.rs`); gli interruttori di «Accesso da Claude Code» (`external_tools::Allowed`, riletti a ogni `tools/list` e chiamata) aggiungono il contesto (`external_tools::context`) e le procedure (una `ProcSession` per server nella chat, chiuse da `ai::chat_end` con `end_sessions`); «Questo Mac» per `type_command`/`open_view` con `external_tools::local_action`; `permission_prompt` per i tool degli altri server MCP (mai / chiedi / sempre) |
| `servers.rs`, `client.rs` | Server MCP dell'utente («Servizi MCP»): configurazioni nella cassaforte, client solo streamable HTTP |
| `dashboard.rs` | Tool `dashboard_*` delle chat: dashboard di una pagina di «Servizi MCP» o dashboard personali (argomento `board`); ogni modifica emette `agent-event` |
| `boards.rs` | Dashboard personali (impostazione `boards`), box come `SavedCall` con `board`; `board_api_call` rilegge il box dal backend prima di una GET, così la pagina non può mandare una richiesta sua |
| `dashboard.rs` (`export_board`, `import_board`) | File di una dashboard (`skipper: "dashboard"`, `version: 1`): i box come `readable` (nomi al posto degli id), reimportati con `to_ids`; un box con una fonte che manca viene saltato, gli avvisi arrivano sospesi |
| `box_versions.rs` | Versioni precedenti dei box cambiati dalla chat (impostazione `box_versions`, 10 per box) e box tolti di recente (`boxes_removed`, 30); il ripristino mette la versione attuale tra le precedenti |
| `board_run.rs`, `board_alerts.rs` | Un box eseguito in Rust senza finestra; ogni minuto gli avvisi scaduti, notifiche al cambio di stato (vedi i flussi) |
| `personal_api.rs` | Tool `my_api_*` sulla raccolta API personale: elenca, chiama (solo GET, `api::strict`), salva richieste e ambienti (anche OAuth); `my_api_secret_ask` chiede segreti e login in un dialogo di Skipper, così la chat non vede mai un token |
| `manual.rs` | Il manuale (`docs/manuale`) per i tool `manual_search` e `manual_read` dell'Assistente, con le stesse sezioni della Guida |

### `drivers/`

| File | Contenuto |
|---|---|
| `mod.rs` | `open()`: tunnel, poi pool `sqlx` (4 connessioni, timeout 15 s), client nativo, handle Redis, MQTT o InfluxDB. `OpenConnection` tiene il tunnel vivo finché vive il pool |
| `native/` | Driver fuori da sqlx, per le funzioni di base (albero, griglia, editor, export, ricerca). `mssql.rs`: SQL Server con tiberius, una sessione annullata si chiude invece di `cancel_query` (lascia il protocollo fuori sincrono), righe da `@@ROWCOUNT`, decimali dal valore grezzo. `oracle.rs`: driver thin `oracledb`, ogni connessione passa da un relay TCP che si chiude per sbloccare una chiamata annullata. `split.rs`: script divisi su `GO` (SQL Server) o `;` e `/` (Oracle) |
| `sql.rs` | Esecuzione query, sessioni per scheda, annullamento, `fetch` per i metadati |
| `meta.rs` | Schemi, oggetti, colonne, DDL, utenti, processi |
| `edit.rs` | Modifiche dalla griglia (UPDATE/INSERT/DELETE per chiave primaria) |
| `ddl.rs` | Editor della struttura (ALTER generati da operazioni strutturate) |
| `users.rs` | Utenti e permessi: SQL generato da `UserOp` con whitelist dei privilegi; ogni `Statement` ha `sql` (mai serializzato) e `display` (password mascherata); verifier SCRAM-SHA-256 calcolato localmente per Postgres |
| `stream.rs` | Lettura a blocchi su una connessione dedicata (export, copia, ricerca) |
| `search.rs` | Ricerca di un valore in tutte le tabelle; ricerca nel catalogo (struttura) |
| `dump.rs` | `mysqldump`/`pg_dump`/`mysql`/`psql` sul server via SSH (o in Docker), compressione gzip sul trasferimento, password via stdin |
| `export.rs`, `import.rs`, `copy.rs` | CSV/JSON/SQL, zip per tabella; import CSV; copia tra connessioni con anonimizzazione deterministica; copia rapida (più tabelle o righe per chiave, upsert/skip, creazione tabella) |
| `tableinfo.rs` | Scheda Info: `information_schema` letto fresco su MySQL 8 (`information_schema_stats_expiry = 0`), `mysql.innodb_*_stats`, `performance_schema`, `pg_stat_user_*`; ogni sezione best effort (note invece di errori); righe al giorno anche su timestamp Unix interi |
| `datadiff.rs` | Confronto dati per chiave primaria: A letta in una mappa chiave → hash delle colonne comuni, B confrontata in streaming (nessun ORDER BY, quindi indipendente da collation e motore); dettaglio delle colonne diverse riletto da A |
| `kv.rs` | Redis: una connessione multiplexata per DB logico (mai `SELECT` su una connessione condivisa), SCAN, lettura dei valori, console con blocklist, MONITOR |
| `kv_tools.rs` | Redis: azioni sul pattern, analisi memoria, export/import/copia `.jsonl`, code Laravel, Pub/Sub, ricerca dentro una chiave |
| `snapshot.rs` | «Annulla in produzione»: le righe che un UPDATE o DELETE sta per toccare, lette per chiave primaria prima di eseguirlo |
| `mqtt.rs` | Broker MQTT (3.1.1 o 5) con rumqttc, anche attraverso il tunnel SSH |
| `influx.rs` | InfluxDB 2.x via API HTTP in sola lettura: bucket, schema, query Flux in streaming |
| `desktop.rs` | Desktop remoti (RDP, VNC) di un server: la risorsa tiene solo il tunnel verso il device |
| `nodered_live.rs` | Il websocket `/comms` di Node-RED mentre la risorsa è aperta: ultimi 500 messaggi di debug ed errori, stato dei nodi, deploy (per le copie dei deploy dall'editor, `crate::nodered::watch`) |
| `nodered.rs` | Node-RED via Admin API (v2) attraverso il tunnel, sulla porta locale fissa della risorsa (origine dell'editor): accesso con o senza adminAuth (token di `node-red-admin`, richiesto di nuovo su 401), flussi con `rev`, deploy `flows` (409 = flussi cambiati); `merge` (nodi per id, si toglie solo con `remove`) e `diff` per flusso delle proposte; `check` (errori solo se introdotti dalla modifica: tipi non installati, fili rotti, id ripetuti; avvisi sui nodi toccati) e `place_new`; `node_html` (cache per handle) |

### `sinlog/`

| File | Contenuto |
|---|---|
| `host.rs` | Host: panoramica del server via SSH in sola lettura (niente sudo), log con `journalctl -f` / `tail -F` |
| `machost.rs` | Host di Questo Mac: gli stessi dati dei server, letti da macOS |
| `runner.rs` | Dove girano i comandi di Host e Docker: un server via SSH o Questo Mac |
| `live.rs` | Grafici dal vivo di Host: un comando SSH che stampa `/proc` ogni 2 secondi |
| `health.rs` | Soglie e giudizio dei controlli (ok, attenzione, problemi): unica fonte per monitor e interfaccia; le stesse soglie sono in `src/lib/thresholds.ts`, confrontate da un test |
| `units.rs` | Azioni sui servizi systemd (con sudo) ed editor dei file delle unità |
| `docker.rs` | Docker sul server con la CLI `docker` via SSH |
| `logs.rs` | Log senza seguirli: ultime righe, ricerca anche nei file ruotati |
| `laravel.rs` | App Laravel sul server: `.env` (risorse da aggiungere), migrazioni, Artisan |
| `timeline.rs` | Timeline di un server: cosa è successo in una finestra di tempo, da quello che Skipper sa già |
| `system.rs` | Sistema (riquadro Uptime): avvii e come sono finiti, riavvio necessario, kernel, aggiornamenti apt in attesa, unattended-upgrades, NTP |
| `svcdiag.rs` | Diagnosi dei servizi: unità in errore o in loop, perché in parole, ultime righe del journal, processi uccisi per memoria esaurita |
| `procs.rs` | CPU e memoria: processi raggruppati per servizio, container o app, ripartizione di CPU e memoria, avvisi con comando (mai eseguito), ogni 3 s via SSH o in locale |
| `diskusage.rs` | Spazio su disco: `du` di una cartella (anche con sudo o su questo Mac), spazio recuperabile noto con il comando di pulizia (mai eseguito) |
| `queues.rs` | Tabelle Laravel `jobs` / `failed_jobs`: riepilogo, retry, forget |
| `multi.rs` | Query multi-server in transazioni READ ONLY, stato replica, controlli della dashboard |
| `multicmd.rs` | Lo stesso comando shell sui server di più connessioni (output raccolto, non interattivo) |
| `diff.rs` | Confronto schemi e script suggerito (mai eseguito) |

## Frontend (`src`)

| Percorso | Contenuto |
|---|---|
| `App.tsx` | Layout, viste (workspace, form, strumenti, guida), vista affiancata, connessioni aperte mantenute montate, scorciatoie globali |
| `features/views.ts`, `lib/lazy.tsx` | Viste caricate alla prima apertura (`lazyView`), per tenere piccolo il bundle iniziale |
| `lib/api.ts` | Wrapper tipizzati di `invoke` (`api`, `sqlApi`, `redisApi`, `toolsApi`, `sinlogApi`, `redisToolsApi`) e `withHostKeyPrompt`; gli altri moduli hanno il loro `*Api` accanto alla funzione |
| `lib/active.tsx` | `useActive()`: se la vista è visibile; i timer e gli aggiornamenti automatici si fermano quando non lo è |
| `lib/colwidths.tsx` | `usePaneSize` e `useTableColumns`: pannelli e colonne ridimensionabili che ricordano la misura |
| `lib/mdEdit.ts` | `markdownEditing`: i tasti Markdown dell'editor delle Note (⌘B/⌘I, ⌘⏎ casella, Tab sugli elenchi, URL incollato → link), i suggerimenti di `[[` e il colore dei `[[…]]`. Le funzioni sullo stato sono pure e provate in `notes.test.ts`; l'anteprima apre i `[[…]]` con `MdContext.wiki` |
| `lib/pasteIndent.ts` | `fileIndent`: l'`indentUnit` come il file (`detectIndent`), sopra quello a spazi del basicSetup. `pasteIndent`: le righe incollate al livello del cursore, in due transazioni (la seconda con `isolateHistory`, così il primo ⌘Z dà il testo com'era incollato). Il rientro della prima riga si sa solo se la copia è stata fatta in un editor di Skipper (`copy`/`cut` lo registrano); da fuori la prima riga conta così com'è |
| `lib/scrollSync.ts` | `useScrollSync`: editor e anteprima Markdown di «Affiancato» (Note, editor dei file) scorrono insieme; l'anteprima segna la riga d'inizio dei blocchi con `<Markdown lineMarks>` (`data-line`) |
| `lib/monitor.ts`, `lib/thresholds.ts` | Stato del monitoraggio (`useMonitor`) e soglie di attenzione / problemi |
| `lib/` | Finestre di dialogo, `Modal`, job, JSON, `phpunserialize`, evidenziazione, larghezza colonne, costruzione dei filtri SQL, `ActiveContext`, `openHelp` |
| `features/connections` | Barra laterale e form della connessione |
| `features/servers` | Workspace del server (barra del server, Panoramica, vista affiancata), form del server, monitoraggio del server (`ServerMonitor.tsx`) |
| `features/home` | Home: ricerca, cose in corso, impegni, problemi delle risorse monitorate, recenti |
| `features/sql` | Workspace SQL, griglia, filtri, editor query, struttura, ricerca, utenti |
| `features/redis`, `mqtt`, `influx` | Workspace Redis, broker MQTT e InfluxDB |
| `features/nodered` | Risorsa Node-RED: Log e Riavvia del servizio (`service.tsx`: quello della risorsa o `nodered_detect_service`, systemctl e docker ps via SSH), l'editor come pagina web con `resourceId` (fuori dagli elenchi di «Pagine web»: `listedPages`; le pagine create prima vengono marcate alla prima apertura), le copie dei flussi con «Cosa è cambiato» (`nodered_copy_diff`: la copia contro la successiva, la più nuova contro i flussi di adesso) e il pulsante Assistente (`useAiContext` + `openChat`; i clic nella pagina nativa non toccano il contesto, lo fa il pulsante) |
| `features/files`, `terminal`, `git` | File (SFTP, S3, locale), terminali, pannello Git |
| `features/sinlog` | Dashboard, Host, multi-server, confronto schemi e dati, code, replica, log, spazio su disco, CPU e memoria |
| `features/docker`, `laravel`, `tunnels`, `desktop`, `api` | Strumenti del server: Docker, Laravel, Tunnel, desktop remoti, API (RDP: appunti condivisi e file sul Desktop del PC in `desktop/rdpClipboard.ts`) |
| `features/procedures`, `agents`, `ai` | Procedure, agenti (indagini, flotta, modalità brave), Assistente |
| `features/local`, `menubar` | Questo Mac (Host, Connessioni, blocchi) e pannelli della barra dei menu |
| `features/serial` | Seriale: `SerialView` (porte, profili, schede, barra della porta, vista messaggi, invio e comandi rapidi) e `SerialTerm` (xterm leggero col renderer DOM, senza la shell del Terminale); funzioni pure in `lib/serial.ts` (hex, messaggi da blocchi e pause) |
| `features/notes`, `texts`, `passwords`, `web`, `pins` | Note, Testi, Password, Pagine web, Fissati |
| `features/projects`, `lib/projects.ts` | Multitasking: una griglia di schede (una per progetto, più le sessioni di nessuno) e il modulo, mostrata solo con `projectsView`. Lo strumento `projects` sta nel layout predefinito, ma la barra laterale e ⌘K lo nascondono finché è spento. `lib/projects.ts` (senza Tauri, testato) raggruppa i pane per sessione, assegna sessioni e Claude Code ai progetti, per nome `progetto-<slug>` (o `cliente-<slug>`, il nome di prima) o per cartella, e ordina le schede. Per cartella, la sessione è del progetto solo se tutti i pane sono nella sua cartella: una sessione di più progetti non si propone mai di chiuderla. Ogni progetto aperto ha una linguetta sua (`ProjectPane`): una colonna con quello che la scheda dice del progetto e, accanto, un `TerminalWorkspace` (`secondary`: non tocca le schede salvate del Terminale del server di sviluppo) e un `FileBrowser` suoi, montati finché la linguetta è aperta, così i progetti non si mescolano. Il terminale riceve sempre una sessione tmux (`TermRequest.tmux`): quella del progetto, o l'ultima usata tra quelle che ha già. Con `projectsClaude` la richiesta porta anche `command: "claude"`, che `TerminalWorkspace` scrive solo nella scheda che apre in quel momento: lo decide `wantsClaude` (sessione che non c'è ancora, oppure senza Claude Code e con tutti i pane al prompt di una shell). La ✕ della linguetta smonta terminale e file e propone di chiudere le sessioni del progetto; le sessioni di nessuno vanno nella linguetta «Altre sessioni». I server del progetto si aprono nella stessa linguetta: `ProjectServer` ospita un `ServerWorkspace` intero e tiene lui quello che di solito tiene `App.tsx` (sezione, `openIds` da `api.listOpen`, risorsa da connettere), con pane `proj:<progetto>:<server>` passato come `navKey`. Finché una linguetta è in primo piano, `setNavInterceptor` (`lib/nav.ts`) le consegna le richieste `navigate` rivolte al server di sviluppo o ai server del progetto: le rilancia con `pane` ed `embedded`, che `App.tsx` ignora, così la vista non cambia. `App.tsx` tiene montata la pagina dopo la prima visita e le passa i moduli di modifica (`onEditServer`, `onEditResource`, `onNewResource`) |
| `features/prompts`, `lib/promptCheck.ts`, `lib/promptAi.ts`, `lib/prompts.ts` | «Prompt», sotto-scheda della linguetta di un progetto di Multitasking (`PromptsPane`). I prompt sono note di tipo `prompt` con il campo `project`, salvate come le Note (stessa base `noteBase` per i conflitti). `promptCheck.ts` (puro, testato) fa i controlli locali: mancanze nella colonna, sottolineature con `@codemirror/lint`. `promptAi.ts` (puro, testato) costruisce il contesto e legge le risposte JSON dei task `promptHints` (sempre `haiku`, con `AiAskOptions.model`) , `promptInterview`, `promptRewrite` («Sistema», in `rewrites()`: senza mascheratura) e `promptAnalyze` di `ai.rs`, e aggiunge risposte e suggerimenti in coda al testo. La revisione di «Sistema» è un `unifiedMergeView` (`PromptSide.tsx`, che tiene anche le sezioni Analisi e Regole ripetute). `repeatedRules` (in `promptCheck.ts`) trova le righe ripetute in almeno 3 prompt del progetto e non ancora in `CLAUDE.md`; le ignorate stanno in `promptIgnoredRules`. `lib/promptTemplates.ts` (puro, testato) ha i modelli già pronti; quelli dell'utente stanno nell'impostazione `promptTemplates`. Il completamento `@` è una fonte in più di `markdownEditing`, perché CodeMirror non accetta due liste `override`. «Invia» passa da `TermRequest.paste` al terminale già nella linguetta (`TerminalApi.paste`), dopo `projects_active_pane`. `lib/prompts.ts` porta i prompt aperti da Note, ⌘K o promemoria alla linguetta del progetto (richiesta in sospeso + evento `connector:prompt`) |
| `features/news`, `lib/news.ts`, `lib/newsText.ts`, `features/home/NewsCard.tsx` | Notizie: pagina con linguette, elenco, lettore (`ArticlePanel`) e specchietti; `reading.tsx` tiene dimensione (CSS `zoom` del testo, perché il markdown ha titoli e tabelle in rem e px), carattere e larghezza, comuni a lettore e specchietti (`news:reading` nel localStorage); la tutta pagina è uno stato di `NewsView`; `NewsBackground` (sempre montato) copia le scelte dell'Assistente nel backend e mostra la scheda del mattino; `lib/news.ts` tiene i numeri di `news:changed` (barra laterale, Home) e le richieste di apertura da altre viste; `newsText.ts` (senza Tauri, testato) prepara il testo di `newsArticle` |
| `features/team`, `settings`, `lock`, `update` | Condivisione con il team, Impostazioni, blocco con Touch ID, aggiornamenti |
| `features/tools` | Dump/ripristino, export/copia, copia rapida, profili di copia, import, pannello attività |
| `features/palette` | Palette dei comandi (⌘K) |
| `lib/dnd.tsx` | Drag & drop con pointer events: i target sono elementi con `data-drop-conn/schema/table`, trovati con `elementFromPoint`; `data-drop-spring` apre la connessione dopo ~700 ms |
| `lib/profiles.ts` | Profili di copia: JSON opaco salvato nel DB locale (`copy_profiles` in `store.rs`), eseguito con gli stessi job `quick_copy_start` / `copy_start` |
| `lib/nav.ts` | Richieste «apri tabella/query» verso un workspace (anche non ancora montato), tabelle caricate, recenti e preferite (localStorage) |
| `features/boards` | Dashboard: pillola «Monitoraggio» (`DashboardView`) e dashboard personali (`BoardsView`, chat a lato, pannello `board:<id>` della vista affiancata); `BoxGrid.tsx` è la griglia dei box, comune con «Servizi MCP»; `BoardPresent.tsx` è lo schermo intero (montato in `App.tsx` sotto i dialoghi, finestra con `setFullscreen`) |
| `features/mcp` | «Servizi MCP»: dashboard di un server MCP, pannello Strumenti, viste dei box (`views/`), `DataTable`, chat di pagina (`McpChat.tsx` → `PageChat`, stato in `pageChat.ts`; le azioni sull'interfaccia della chat, tranne `dashboard`, vanno a `runAction`) |
| `lib/recipe.ts`, `lib/recipeRun.ts`, `lib/boards.ts`, `lib/cellFormat.ts` | Ricette dei box (trasformazione nel QuickJS del backend), instradamento delle chiamate e `autoOk`, elenco delle dashboard e stato degli avvisi, formato delle celle |
| `lib/window.ts`, `lib/session.ts`, `lib/textsOwner.ts` | Identità della finestra (`WINDOW_LABEL`, `WINDOW_ID`, `isMainWindow`), sessione salvata per finestra (chiavi `…@<id>`), Testi in una finestra alla volta |
| `lib/dialog.tsx`, `Modal.tsx`, `ContextMenu.tsx`, `SecretInput.tsx`, `prodConfirm.ts`, `dangerous.ts` | Dialoghi a promise (`confirmDialog`, `formDialog`), finestre con aiuto, menu contestuali, campi password, conferme di produzione, SQL rischioso |
| `lib/inputs.ts`, `rightclick.tsx`, `links.ts`, `gestures.ts`, `nativeDrop.ts` | Comportamenti globali importati da `main.tsx`: niente correzione automatica, tasto destro di Skipper, link nel browser, gesti del trackpad e zoom, drop dal Finder |
| `lib/serverList.ts` | Elenco dei server della barra laterale (`settings.sidebarServers`): ordine dei workspace per nome con quelli trascinati prima, nascosti, ordinamento dei server (nome con numeri, ultimi usati da `loadRecent`, a mano), righe compatte e cosa mostrare, filtro; funzioni pure, testate in `scripts/tests/serverList.test.ts` |
| `lib/settings.ts`, `theme.ts`, `accents.ts`, `sidebarLayout.ts`, `toolOrder.tsx`, `toolPanes.ts`, `rightTabs.ts` | Impostazioni dell'interfaccia, tema e accento, barra laterale (`sidebarLayout`: ordine, cartelle dell'utente con id `f:…`, nomi e icone, `hidden`, voci dell'utente `items` con id `s:…` messe tra gli strumenti: `pane` usa gli id e `PinsApi.open` dei Fissati, `query` e `cmd` rileggono query e comando al clic, il comando va al Terminale con `navigate` come dal menu ⚡ (parametri, `{app}`, conferma su produzione); tutto passa da `normalizeLayout`), ordine e strumenti affiancabili |
| `lib/aiContext.ts`, `aiText.ts`, `openstore.ts`, `openitems.ts`, `backstack.ts` | Contesto per «Chiedi a Claude», testi dell'Assistente, cose aperte («In corso», ⌃Tab), Indietro/Avanti |
| `features/help` | Guida in app: renderer Markdown, indice, ricerca; contenuti da `docs/manuale`, dal CHANGELOG (Novità) e da `docs/tecnico` (gruppo «Come è fatto Skipper») |

I valori Redis viaggiano come `RBytes { text, hex? }`: `hex` è presente quando i byte non sono UTF-8 valido, ed è quello che il backend usa per indirizzare esattamente la chiave o il valore.

## Flussi principali

### Apertura di una connessione

1. `open_connection(id)`: `manager` legge la configurazione dallo store e i segreti dal Portachiavi.
2. Se c'è SSH, `SshPool` apre o riusa la sessione e `Tunnel::open` crea un ascolto locale su `127.0.0.1:0` inoltrato all'host/porta del database **visti dal server**.
3. Viene verificato subito che la destinazione sia raggiungibile (fallisce presto se SSH non funziona).
4. Si crea il pool `sqlx` o l'handle Redis verso l'estremità locale del tunnel.

Chiave host sconosciuta: il backend restituisce `hostKeyUnknown` con l'impronta. Il frontend (`withHostKeyPrompt`) chiede conferma, chiama `trust_host_key` (che aggiunge la chiave a `known_hosts`) e riprova una volta. Chiave cambiata: `hostKeyChanged`, nessuna eccezione automatica.

### Operazioni lunghe (job)

I comandi `*_start` ricevono un `jobId` e un `Channel<JobEvent>`. `spawn_job` registra il token di annullamento, esegue il lavoro in un task e invia Progress/Done/Failed; `job_cancel(jobId)` annulla. Lato UI `lib/jobs.ts` (`startJob`) alimenta `JobsPanel`. MONITOR, Pub/Sub, analisi memoria e ricerca usano canali dedicati.

### Dashboard personali e avvisi

Una dashboard personale (`mcp/boards.rs`, impostazione `boards`) è una griglia di box. Ogni box è un `SavedCall` con `board` che contiene una **ricetta** (`servers::Recipe`): `calls` (un tool di un server MCP dell'utente, un tool di Skipper tra `servers::SKIPPER_BOX_TOOLS` (`worklog_hours`, `news_read`, `news_categories`, eseguiti da `servers::skipper_box_call`), o una GET della raccolta API personale), `transform` (il corpo di una funzione JS di `results`) e `render` (table, list, kpi, markdown, bar, line, donut, progress, timeline, status). Una dashboard può avere **variabili** (`Board.vars`, `dashboard_set_vars`): negli argomenti `{{var.nome}}` (`resolveVars` in `recipe.ts`, `boards::resolve_vars` in Rust), nella trasformazione il secondo parametro `vars`; le GET sostituiscono le variabili nel backend (`board_api_call` con i valori scelti, accettati solo se tra le opzioni), gli avvisi usano i predefiniti. Le opzioni di vista del box (`table`: ordinamento, colonne, filtri sulle righe `filters`/`filterCols`, colori a regole `colors`) sono solo dell'interfaccia (`DataTable`, `FilterBar`, `lib/cellFormat.ts`): non toccano chiamate, trasformazione né avvisi; `dashboard.rs` (`table_check`) ne controlla la forma quando le scrive la chat. Claude scrive la ricetta una volta; poi Skipper la riesegue da solo, senza Claude.

1. Con la finestra aperta, `RecipeBox` (`BoxGrid.tsx`) esegue le chiamate in ordine: le GET con `board_api_call` (che rilegge il box dal backend e applica `api::strict`), i tool di Skipper con `mcpServersApi.skipperCall`, i tool MCP con `mcpServersApi.call`.
2. La trasformazione gira nel QuickJS del backend (`recipe_transform` in `src-tauri/src/recipe_js.rs`: niente I/O, fermata dopo 3 s) e il valore viene controllato contro `render`.
3. Avvisi («avvisami se…»): `mcp::board_alerts` ogni minuto sceglie i box con un avviso scaduto e li esegue in Rust con `board_run.rs`, solo se girano da soli (`autoOk`: tool che solo leggono e consentiti «Sempre», GET personali, ore). Trasformazione e condizione girano in `recipe_js.rs` (QuickJS, senza I/O).
4. Un cambio di stato (condizione vera, ritorno alla normalità, tre errori di fila) va a `notify::dispatch` (notifica di macOS, ntfy, Google Chat); lo stato è salvato in `board_alerts.state` ed emesso come `board-alerts`, che accende il pallino rosso. «Controlla ora» chiama `board_alert_check`.

### Chat di pagina e modifica delle dashboard

`PageChat` (`src/features/mcp/McpChat.tsx`, stato per chiave in `pageChat.ts`) è la chat accanto a una dashboard. Su una pagina di «Servizi MCP» la chiave è l'id del server e `chat_start` riceve `dashboard: <server>` (la chat vede solo quel server, i tool di Skipper e i `dashboard_*` della pagina); su una dashboard personale la chiave è `board:<id>` ed è una chat dell'Assistente generale. Claude modifica la dashboard con i tool di `mcp/dashboard.rs` (`dashboard_add_box`, `dashboard_update_box`…), e per richieste e segreti usa i `my_api_*`. Dopo ogni modifica `agent-event` (`dashboard` o `board-open`) arriva a `runAction` in `src/features/ai/chatStore.ts`, che ricarica i box o apre la dashboard.

### OAuth per le API dei portali

1. La chat salva un ambiente della raccolta personale con `my_api_env_save` e la configurazione OAuth (non segreta) in `data.oauth`.
2. Con `my_api_secret_ask` (`oauth: true`) Skipper mostra un dialogo (`ProposalDialog.tsx`) dove l'utente scrive l'eventuale client secret e l'host a cui il token potrà andare.
3. Approvato, `api_oauth_connect` → `oauth::connect`: con `authorization_code` listener su 127.0.0.1, PKCE S256 e `state`, browser, attesa fino a 5 minuti e scambio del codice; con `client_credentials` richiesta diretta. Client secret e refresh token vanno nella cassaforte, l'access token resta in memoria.
4. Nell'invio `{{oauth_token}}` è risolto da `oauth::access` (rinnovo automatico) e `api/strict.rs` lo manda solo all'host confermato, in HTTPS, mascherandolo nelle risposte. Se cambiano provider o host il login viene dimenticato.

### Più finestre

⌘⇧N (`appmenu.rs` → `windows::window_new`) apre la prima etichetta `main-N` libera, con un id proprio in `window.__SKIPPER_WINDOW__`. Il backend è uno solo e la finestra `main` tiene i lavori in background (lato interfaccia `isMainWindow()`: team, aggiornamenti, tutorial). `src/lib/session.ts` salva la sessione di ogni finestra sotto `chiave@<id>`; una finestra nuova parte dalla Home. `windows.rs` chiude terminali e sessioni SQL della finestra distrutta, salva posizioni ed elenco in `windows.json` (con ⌘Q l'elenco resta, per «Come alla chiusura»). Pagine web e Testi seguono la finestra che li mostra: le pagine tornano alla principale quando una secondaria si chiude, i Testi hanno un solo proprietario (`texts_owner.rs`).
