# Sicurezza

Skipper lavora sui database di produzione dei clienti. Le scelte qui sotto sono vincoli di progetto: le modifiche che li toccano vanno discusse.

## Segreti

- Le password (DB e SSH, passphrase delle chiavi, sudo ricordata, token) stanno nella **cassaforte** (`vault.rs`): il file `secrets.vault` nella cartella dati dell'app, cifrato AES-256-GCM (permessi 600, copia `.bak` a ogni scrittura). La sua chiave casuale è l'**unico** elemento nel Portachiavi (`keyring`, servizio `it.sintattica.connector`, account `vault:key`). Motivo: senza Team ID Apple, macOS lega «Consenti sempre» alla singola build e dopo ogni aggiornamento chiederebbe ogni password. La chiave nuova si crea solo se il file non esiste; un accesso negato al Portachiavi fa ripiegare la sessione sugli elementi singoli, senza mai ricreare la cassaforte. I vecchi elementi (`{id}:db`, `{id}:ssh`…) vengono letti una volta e copiati nella cassaforte, e restano nel Portachiavi per un eventuale ritorno a una versione precedente. `ConnectionConfig` non ha campi per i segreti; lo store SQLite contiene solo metadati.
- `has_secrets` restituisce solo booleani: l'interfaccia non riceve una password salvata. Unica eccezione: la password VNC/RDP delle risorse desktop (`desktop_vnc_password`), che serve a noVNC nel webview.
- Touch ID (`auth.rs`) esiste solo su macOS: altrove una build di sviluppo prosegue senza chiedere, una build di rilascio rifiuta (password, backup con i segreti, sudo senza password restano chiusi).
- **Password** (`passwords.rs`): i metadati (nome, sito, utente) nella tabella `logins`, password e note nella cassaforte (`{id}:pw`, `{id}:note`). Escluse da team e MCP. `pw_reveal`, `pw_copy` e `web_fill` passano per `passwords::unlock`: Touch ID (`auth::confirm`), poi una finestra di N minuti (`passwords.unlockMinutes`), chiusa da `relock()` al blocco dello schermo (`lockwatch`). Gli appunti vengono svuotati dopo 30 s se contengono ancora la password.
- **Pagine web e password**: lo script della pagina non è fidato. Il login inviato (`window.open` a `connector.invalid/cred?o&u&p`, mai caricato né scritto nei log) è accettato solo se il sito dichiarato coincide con quello dove la pagina è davvero (`w.url()`) o con quello del suo indirizzo salvato. La password resta in Rust (`PENDING`) fino a «Salva»: all'interfaccia arrivano solo sito e utente. `web_fill` ricontrolla `w.url()` prima e dopo Touch ID e passa i valori allo script con `serde_json` (niente interpolazione di stringhe).
- I segreti SSH risolti restano in memoria nel `SshTarget` per permettere al pool di ricollegarsi.

### Password che non devono comparire in chiaro

- **Gestione utenti** (`drivers/users.rs`): ogni `Statement` ha `sql`, con il segreto e marcato `#[serde(skip)]`, e `display`, con la password sostituita da `'••••'`. All'interfaccia e nei messaggi d'errore arriva solo `display`. `apply_user_ops` non scrive nella cronologia.
- **Postgres**: la password viene inviata come verifier `SCRAM-SHA-256$4096:…` calcolato nel client (come `\password` di psql), quindi non compare in `log_statement` né in `pg_stat_activity`.
- **Dump e ripristino**: la password passa via stdin (`IFS= read -r MYSQL_PWD` / `PGPASSWORD`), mai sulla riga di comando visibile con `ps`.
- **Cronologia dell'editor SQL**: `Store::add_history` passa testo ed errore per `redact::redact_secrets`, che sostituisce con `'••••'` i letterali dopo `IDENTIFIED [WITH plugin] BY|AS [PASSWORD]`, `SET PASSWORD … =`, `[ENCRYPTED] PASSWORD`, `*_PASSWORD =`, `REPLACE` (in ALTER USER) e `password=` nelle stringhe di connessione. Gestisce `''`, `\'`, `$$…$$` e i letterali troncati nei messaggi d'errore. All'apertura, `scrub_history` ripulisce le voci salvate prima di questa protezione.
- Le **query salvate** dall'utente non vengono modificate: sono testo scelto esplicitamente.

> [!NOTE]
> L'oscuramento è basato su pattern: copre le sintassi di MySQL/MariaDB e PostgreSQL elencate nei test di `redact.rs`. Se si aggiunge un caso, aggiungere anche il test.

## Trasporto

- I database dei server si raggiungono attraverso SSH (di solito dentro una VPN), con tunnel su `127.0.0.1`.
- Chiavi host: verifica su `~/.ssh/known_hosts`. Policy `Ask` (alla prima connessione conferma dell'utente con impronta); chiave cambiata = errore bloccante.
- TLS verso MySQL/Postgres dentro il tunnel è `Preferred`, senza verifica del certificato: il trasporto è già cifrato e i certificati dei server sono di solito autofirmati.
- Senza SSH, verso un host che non è questo computer, MySQL e Postgres verificano il certificato (`VerifyIdentity`/`VerifyFull`, `drivers::tls_checked`) salvo `tls_insecure`; le connessioni salvate prima della 1.47 (campo assente) restano senza verifica.
- Tunnel raggiungibili dal browser a porta fissa (tunnel `http`, Node-RED): la prima richiesta HTTP passa solo con un `Host` di questo computer (`ssh/http_guard.rs`: loopback, `localhost`, `*.localhost`, nomi di `/etc/hosts` su loopback), contro il DNS rebinding; il resto (TLS, protocolli dei database, server che parlano per primi) passa com'è. I tunnel dei driver a porta casuale non hanno il controllo: lo strumento API manda il `Host` vero.
- SSH protegge solo il tratto fino al server SSH: quando il tunnel porta a un altro host della sua rete (InfluxDB, Node-RED, RDP, API su un indirizzo IP), quel tratto non è autenticato e i certificati TLS non sono verificati.

## Pagine web e file scaricati

- La finestra principale ha una CSP (`tauri.conf.json`): solo script dell'app (più WebAssembly per RDP), nessun `eval`, connessioni solo verso l'IPC di Tauri e i ponti locali `ws://127.0.0.1`, nessun frame, form o `<base>`. Un testo che arriva da un server e finisse nel DOM non può caricare script né mandare dati fuori. Le trasformazioni JavaScript delle ricette girano nel QuickJS del backend (`recipe_js.rs`), senza I/O.
- Le pagine web affiancate non hanno accesso ai comandi di Skipper. I tasti che inoltrano all'interfaccia passano da `connector.invalid/key/press:…`, che anche lo script della pagina può aprire: `forwarded_key` accetta solo quelli dello script iniettato (⌃Tab, ⌘⌥←/→, ⌘1-9, ⌘, ⌘\ ⌘⇧\ F1).
- Scaricando una cartella (SFTP, S3, FTP), i nomi che arrivano dal server diventano componenti del percorso locale solo se non sono vuoti, `.`, `..` e non contengono `/` o NUL (`safe_name` in `files/transfer.rs`): un server ostile non può scrivere fuori dalla cartella scelta.
- I parametri Argon2 letti da `team.json` hanno un massimo (1 GiB, 20 passaggi, 16 corsie): l'archivio sta su un server condiviso.

## Aggiornamenti e rilasci

- L'app installa solo aggiornamenti firmati con la chiave del progetto (`tauri-plugin-updater`, chiave pubblica in `plugins.updater.pubkey`). La chiave privata sta solo nei secrets di GitHub e in una copia offline: chi controlla la release o il traffico non può far installare un binario diverso.
- `latest.json` e i file arrivano in HTTPS da GitHub. Il workflow dei test gira anche sulle pull request, ma senza secrets; quelli dei collaboratori esterni partono solo dopo l'approvazione del manutentore.
- Il workflow di rilascio parte solo dai tag `v*` o da un avvio manuale, e le chiavi di firma stanno nell'ambiente `release`. Il job resta in attesa finché il manutentore non approva, quindi un token rubato o un workflow modificato non bastano per pubblicare un aggiornamento firmato.
- Un ruleset impedisce di cancellare o spostare i tag `v*`, e `main` non accetta force push.
- Il punto debole resta l'account GitHub del manutentore: 2FA con app o chiave di sicurezza, e pochi token personali con scadenza.
- L'app è firmata con un certificato self-signed (nessun Team ID, nessuna notarizzazione): Gatekeeper chiede di sbloccarla al primo avvio scaricata dal browser. Gli aggiornamenti successivi arrivano dall'app, senza quarantena.

## Produzione

Le connessioni con `production: true` hanno conferme rinforzate, applicate lato interfaccia:

- **Editor SQL**: conferma per DROP/TRUNCATE/ALTER/RENAME/GRANT/REVOKE e DELETE/UPDATE senza WHERE.
- **Griglia**: conferma evidenziata.
- **Struttura, ripristino, import con svuotamento, eliminazione utenti, azioni Redis sul pattern**: bisogna riscrivere un nome (tabella, connessione o utente).
- **Redis**: ogni scrittura mostra il comando prima di eseguirlo.

Alcune protezioni sono anche **lato server**, perché non dipendono dall'interfaccia:

- **Query multi-server**: una sola istruzione di lettura, controllata sintatticamente, eseguita in `START TRANSACTION READ ONLY` / `BEGIN READ ONLY` + ROLLBACK (`PRAGMA query_only` per SQLite).
- **Redis**:
  - pattern `*` rifiutato senza flag esplicito (`check_pattern`);
  - blocklist della console: sottoscrizioni, MONITOR, comandi bloccanti, gestione della connessione;
  - `SELECT` rifiutato fuori dalla console.
- **Utenti**: whitelist dei privilegi; il backend rifiuta di eliminare, bloccare o rinominare l'account in uso.

## Accesso da Claude Code

- Porta fissa su `127.0.0.1` (47823 di serie) con token Bearer; `local_request` rifiuta le richieste con `Origin` o con `Host` non locale (niente pagine web, niente DNS rebinding).
- Hook del plugin (`mcp/plugin/hook.sh`): manda un nonce casuale; Skipper risponde con `X-Skipper-Proof` = HMAC-SHA256 della chiave dell'hook (`external::hook_key`, nella cassaforte, opzione `sensitive` del plugin) su nonce e corpo. L'hook la verifica con `perl` (la chiave resta nell'ambiente, non sulla riga di comando) e ignora le risposte senza firma valida. Senza risposta valida, un comando che nomina un server di produzione (`prod-hosts.txt` nella cartella del plugin, scritto da `prodguard::write_hosts`) dà «ask»; gli altri vanno avanti come senza plugin.
- Rischio residuo: il canale MCP di Claude Code (`.mcp.json`) manda il token a chi ascolta sulla porta e non può verificare il server. Con Skipper chiuso, un programma locale che occupa la porta può leggere il token e rispondere agli strumenti; non può però dare risposte all'hook né approvare comandi.

## Server dei clienti

- Il monitoraggio (`sinlog/host.rs`) è in **sola lettura**: nessun `sudo`, nessun Docker, nessun riavvio. I nomi dei servizi per i log sono validati prima di comporre il comando.
- Azioni sui servizi (`sinlog/units.rs`): `sudo -S` con la password ricordata nella cassaforte (`SUDO_SECRET`), dopo Touch ID (`confirm_or_recent`).
- Modalità brave (`mcp/brave.rs`, `mcp/shell.rs`): sudo senza password per l'agente.
  - Attivazione: un solo `sudo -S` con la password digitata (non salvata) controlla con `visudo -cf` e installa `/etc/sudoers.d/90-connector-brave` (`NOPASSWD: ALL` per l'utente SSH, oppure con «solo servizi» un elenco di percorsi assoluti più `cat`/`rm -f` del file e `systemctl stop` del timer; `NOTAFTER` dove supportato), poi avvia sul server un timer che lo rimuove solo se il file ha ancora il suo codice di generazione (`connector-brave-gen`), così un timer vecchio non accorcia una prolunga.
  - Prolunga: con «tutto» lo stesso script con `sudo -n`, con «solo servizi» di nuovo con la password; sempre entro il massimo delle impostazioni.
  - Touch ID (`auth.rs`, LocalAuthentication con DeviceOwnerAuthentication): chiesto dal backend dopo l'approvazione di un comando pericoloso (anche se reso pericoloso dalla modifica dell'utente), all'attivazione e alla prolunga; si disattiva nelle impostazioni.
  - Revoca: `sudo -n systemctl stop` del timer e `sudo -n rm -f` del file, come comandi separati (permessi anche con «solo servizi»).
  - Team: per i server condivisi un avviso cifrato con la chiave del team in `brave/<id>.json` dell'archivio (chi, fino a quando, motivo, scope; AAD `brave:<id>`), letto da `team_sync` e ignorato dopo la scadenza. Nessun segreto.
- Mail ripulita (`mailclean.rs`): a Claude Code dell'utente vanno i messaggi mascherati (`mask: true`) e le immagini della mail così come sono (finora andavano solo all'agente dell'indagine), al massimo 3,5 MB l'una; si spegne in Impostazioni → Google. Il prompt tratta mail e immagini come dati.
- Richieste da helpdesk (`helpdesk.rs`): a Claude va il testo della mail mascherato (`mask: true`), con mittente e oggetto; nell'archivio del team, cifrate in `req/<id>.json` (AAD `req:<id>`), vanno il nome e il dominio del mittente (non l'indirizzo), l'oggetto, il testo mascherato (`mask::free_text`) e la classifica. La mail completa resta in Gmail: il dialogo la rilegge dalla casella di chi prende la richiesta (`rfc822msgid:`). Il ciclo legge solo le mail del gruppo, mai la posta personale.
- Casi passati (`mcp/history.rs`): `investigation_search`, `investigation_read` e `helpdesk_requests` leggono indagini e richieste di **tutti** i server, anche da una sessione su un server solo, così un agente vede casi di altri clienti. Escono sempre da `mask::free_text`, sono in sola lettura e le descrizioni dicono di non citarli al cliente; le scritture (`investigation_note`/`_close`/`_resume`) restano legate al server e all'indagine della sessione. Lo storico delle richieste (`reqold/`) è cifrato come `req/` (AAD `req:<id>`).
- Indagini dei server condivisi (`team/investigations.rs`): cifrate con la chiave del team in `inv/<id>.json` (AAD `inv:<id>`) e `inv/<id>/<n>.json` per gli screenshot (AAD `invimg:<id>:<n>`). Escono dal Mac solo il testo che riceve l'agente (mascherato se scelto), screenshot, storia ed esito; il testo originale e il thread Gmail no (`shared_copy`). Gli id vanno nei percorsi solo nella forma UUID con trattini (`check_inv_id`).
  - Agenti: finché la regola esiste, gli agenti sul server sono rifiutati.
  - `shell_exec` è offerto solo alle sessioni locali (Claude Code sul Mac, avviato con `--tools WebSearch`). Classifica i comandi (letture semplici senza sintassi di shell → subito; altri → approvazione; pericolosi o con segreti → sempre approvazione con avviso; le opzioni che scrivono si riconoscono anche raggruppate, attaccate al valore o abbreviate, `git branch`/`remote` solo per elencare e niente opzioni prima del sottocomando di git), li esegue con `timeout` senza stdin né tty e maschera l'output.
  - La finestra «approva automaticamente» copre solo `Class::Ask`. `Class::AskStrict` chiede sempre, senza la scelta dei minuti: sintassi di shell (`SHELL_SYNTAX`: liste, redirezioni, sostituzioni, a capo, barra rovescia; non le pipe di sole letture), `sudo`/`su` & co., shell, interpreti e programmi che ne lanciano altri (`RUNS_CODE`, `python*`, `php -r/-d…`, `find -exec`, `git -c`, `docker exec/run`), programmi di rete (`NETWORK`). Sono pericolosi (`dangerous`) anche il codice passato a una shell (`| sh`, `<(curl`, `base64 -d |`), `nc -e`/`socat exec:`, `chmod +s`/`setcap` e le scritture in cron, systemd e profili della shell.
- Le operazioni Redis massive usano SCAN e lotti di 500 con pause di 2 ms, sono annullabili e usano `UNLINK` al posto di `DEL`.
- MONITOR si ferma da solo dopo 10 minuti, Pub/Sub dopo 1 ora.
