# Server e risorse

I server sono raggruppati in **workspace** (un prodotto o un'area di lavoro: SinLog, Portale…). Ogni **server** è la macchina remota a cui Skipper si collega in SSH (attraverso NetBird), oppure **questo computer** per i database in Docker usati in sviluppo. Dentro un server ci sono le sue **risorse**: i database (MySQL, PostgreSQL, SQL Server, Oracle, SQLite), Redis, i broker MQTT, InfluxDB, S3 e i desktop remoti (RDP e VNC) che si raggiungono da lì. Il tunnel SSH si inserisce **una volta sola**, nel server; **File**, **Terminale** e **Host** sono strumenti del server e funzionano anche senza aprire un database.

Le password non vengono mai scritte su file: sono salvate nel **Portachiavi** di macOS.

![Il form di una risorsa](img/connessione.jpg)

## Creare un server

1. Premi **+** in cima alla barra laterale (oppure il **+** accanto al nome di un workspace).
2. Compila nome, workspace e **Dove si trova** (descritti sotto). Con **Test SSH** verifichi l'accesso al server.
3. Premi **Salva e aggiungi risorsa**: si apre subito il form della prima risorsa.

Per modificarlo in seguito premi **Server** nell'intestazione, oppure tasto destro sul server nella barra laterale → **Modifica server…**. **Annulla** chiude il form; se hai cambiato qualcosa chiede conferma prima di scartare le modifiche.

### Generale

- **Nome**: come comparirà nella barra laterale; conviene che dica cliente e ambiente (es. «Acme prod», «Acme uat»).
- **Workspace**: raggruppa i server nella barra laterale (es. «SinLog», «Portale»). Mentre scrivi vengono proposti quelli già esistenti. Produzione e UAT dello stesso cliente sono due server dello stesso workspace.
- **Tag**: parole separate da virgola, usate per filtrare.

### Produzione e colore

Spunta **Server di produzione** per tutti i server con dati reali. Vale per **tutte le sue risorse** e per File e Terminale:

- la striscia rossa in cima e il badge **PRODUZIONE** nell'intestazione;
- conferme rinforzate per le azioni distruttive: per le più pericolose devi riscrivere il nome della risorsa o della tabella;
- le modifiche finiscono nel [Registro produzione](12-sicurezza.md#registro-produzione).

Il **colore** è il pallino accanto al nome nella barra laterale. Un secondo clic sul colore scelto lo toglie e il pallino torna grigio. Nella barra laterale i server di produzione non hanno un segno a parte (di solito lo sono quasi tutti): lo dice il suggerimento al passaggio del mouse, e una volta aperti la striscia rossa.

Vedi anche [Produzione e sicurezza](12-sicurezza.md).

### Dove si trova: tunnel SSH

Di solito i database dei server non sono raggiungibili direttamente: Skipper si collega in SSH al server e da lì raggiunge le risorse. Scegli **Server remoto (tunnel SSH)** e compila:

- **Host SSH**: il nome NetBird o l'indirizzo del server (es. `sinlog-globex`).
- **Porta** (di solito 22) e **Utente** (es. `deploy`).
- **Autenticazione**:
  - **ssh-agent** (consigliata): usa le chiavi caricate nell'agent (`ssh-add`) o nel Portachiavi di macOS;
  - **File chiave**: percorso della chiave privata (es. `~/.ssh/id_ed25519`) ed eventuale passphrase;
  - **Password**: la password SSH, salvata nel Portachiavi.
- **App Laravel** (facoltativo): la cartella dell'applicazione (es. `/var/www/sinlog`). Serve per la sezione Laravel, i log, gli agenti e `{app}` nei comandi. Il nome dell'app viene dalla cartella (`/home/deploy/sinlog/current` → «sinlog»).

  Se sullo stesso server girano più applicazioni (per esempio `/home/deploy/sinlog/current` e `/home/deploy/magazzino/current`), aggiungile con **+ Aggiungi un'altra app sullo stesso server**: per ognuna un nome e la cartella. La prima riga resta l'app di serie, quella usata quando non scegli. L'elenco si condivide con il team insieme al server. Con più app, la sezione [Laravel](09-server-e-code.md#laravel), i [Log](09-server-e-code.md#log), il [Terminale](092-terminale.md#comandi-rapidi), le [Procedure](0925-procedure.md), le rotte nello strumento [API](094-api.md) e la [Nuova indagine](103-agenti.md#nuova-indagine) chiedono su quale app lavorare.
- **Cartella iniziale di «File»** (facoltativa): dove si apre il browser dei file; vuota = il percorso dell'app, poi la home.

Per i database in Docker sul Mac scegli invece **Questo computer**: le risorse si raggiungono direttamente (di solito `127.0.0.1` e la porta pubblicata dal container). File, Terminale e Host non sono disponibili.

> [!NOTE]
> La prima volta che ti colleghi a un server, Skipper mostra l'impronta della sua chiave SSH e chiede di confermarla. Se in seguito la chiave cambia, la connessione viene bloccata: potrebbe essere un server diverso da quello atteso. Verifica con il sistemista prima di accettare.

### Inoltro dell'agente SSH

Per fare `git push` e `git pull` sul server con la **tua** chiave, per esempio verso GitHub, attiva **Inoltra l'agente SSH di questo Mac** sotto l'autenticazione. Senza inoltro git sul server trova solo le chiavi del server, e se quella chiave ha una passphrase il [pannello Git](099-git.md#fetch-pull-e-push) non può chiederla.

- Vale solo per il **Terminale** e per il **pannello Git**, che usano una connessione SSH a parte. Gli strumenti degli agenti (MCP) e le altre funzioni restano sulla connessione normale e non ricevono l'agente. I programmi lanciati nel terminale sì, compresi gli agenti avviati lì.
- Usa le chiavi caricate nell'ssh-agent del Mac (`ssh-add -l`), anche se ti colleghi al server con un file chiave o con la password.
- Se il server non permette l'inoltro (`AllowAgentForwarding no` in `sshd_config`), git continua a chiedere l'accesso.
- **Rischio**: mentre sei collegato, chi è root sul server può usare le tue chiavi per collegarsi altrove a nome tuo. Attivalo solo sui server di cui ti fidi, come quelli di sviluppo, non sui server dei clienti.
- È una scelta di questo Mac: non viene condivisa con il team.
- Dopo averlo attivato, apri un **nuovo** terminale: quelli già aperti non lo ricevono.

## Creare una risorsa

Dalla **Panoramica** del server premi **Aggiungi risorsa** (oppure **+ Aggiungi risorsa** in fondo alle risorse del server nella barra laterale, il tasto destro sul server → **Aggiungi risorsa…**, o ⌘K). Il form chiede:

- **Nome** (es. «sinlog», «report»), **Server** da cui si raggiunge e **Tipo**: MySQL / MariaDB, PostgreSQL, SQLite, Redis, SQL Server, Oracle, MQTT, InfluxDB, S3, desktop remoto (RDP) o VNC. Cambiando tipo la porta si aggiorna da sola, se non l'avevi modificata.
- **Tag**: il tag `sinlog` preseleziona la risorsa negli strumenti multi-cliente; il tag `replica` fa controllare la replica nella dashboard.
- **App Laravel di questa risorsa**: a quale app del server appartiene (code, migrazioni, `.env`). Di serie è l'app di serie del server; con più app scegli l'altra dal menu, oppure **Altro percorso…** per una cartella che non è nell'elenco del server.
- **Note** sulla risorsa (quelle sul cliente stanno nel server).

### Dal .env dell'app Laravel

Se il server ha il **percorso app Laravel**, Skipper può leggere il suo `.env` invece di copiare a mano host e password:

- **Rileva dal .env** nella Panoramica (dall'app di serie) o nella sezione Laravel (dall'app scelta in alto) propone tutte le risorse che trova; quelle lette da un'altra app vengono collegate a quell'app. Trova il database (`DB_*`) e gli altri database con un prefisso (es. `REPORT_DB_HOST`), Redis (`REDIS_*`), il broker MQTT (`MQTT_*`) e InfluxDB (`INFLUX_*`). Puoi cambiare il nome, togliere quelle che non servono (quelle già presenti sul server sono segnate e non selezionate) e aggiungerle in un colpo.
- **Compila dal .env** nel form di una risorsa riempie host, porta, utente, database e password del tipo scelto; poi controlli e salvi.

Le password lette finiscono nel Portachiavi, come quelle scritte a mano. Il `.env` si legge come utente SSH, quindi serve che possa leggerlo (di solito sì: il file è suo o del suo gruppo).

Il riquadro **Raggiunta da** ricorda il server, il tunnel e se è di produzione o condiviso: queste impostazioni si cambiano nel server.

## Database

- **Host**: con il tunnel SSH è l'indirizzo **visto dal server** (quasi sempre `127.0.0.1`, oppure l'IP di un altro server raggiungibile da lì).
- **Porta**: 3306 per MySQL, 5432 per PostgreSQL, 6379 per Redis, 1433 per SQL Server, 1521 per Oracle.
- **Utente** e **Password**. Per Redis l'utente serve solo con le ACL.
- **Database**: il database predefinito. Per MySQL è facoltativo (potrai sceglierlo dalla barra degli strumenti). Per Redis c'è **DB iniziale**, il numero di DB aperto alla connessione.
- **Non verificare il certificato TLS del database**: c'è solo per MySQL e PostgreSQL senza tunnel SSH, verso un altro computer. Di serie Skipper controlla il certificato del server (il nome e chi l'ha firmato), così nessuno in mezzo può fingersi il database. Spuntala per un server con un certificato autofirmato o senza TLS, su una rete di cui ti fidi. Le connessioni create prima della versione 1.47 la hanno già spuntata; con il tunnel SSH il certificato non si controlla, perché il tratto è già protetto.
- Per SQLite si indica solo il **File SQLite** (conviene metterlo in un server «Questo computer»).
- Per SQL Server vedi [SQL Server](#sql-server), per Oracle [Oracle](#oracle).

### Le password salvate

Quando una password è già nel Portachiavi il campo mostra «•••••• salvata».

- Lasciando il campo vuoto la password salvata **resta** com'è.
- Scrivendo una nuova password la sostituisci.
- Per toglierla del tutto usa il link **rimuovi** sopra il campo (e **annulla rimozione** per ripensarci).

## SQL Server

Una connessione SQL Server lavora su **un solo database**, come PostgreSQL: nel campo **Database** scrivi quello da aprire; vuoto, si apre il database predefinito dell'utente (spesso `master`). Il selettore nella barra degli strumenti mostra gli **schemi** di quel database (`dbo` e gli altri). Per un altro database aggiungi un'altra risorsa allo stesso server.

- Si accede con utente e password di SQL Server (autenticazione SQL); l'accesso Windows/Active Directory non è supportato.
- Il traffico è cifrato con TLS; il certificato del server non viene verificato, come per MySQL (dentro il tunnel SSH è già protetto).
- Sono disponibili: albero degli oggetti, griglia con filtri, ordinamento e modifiche, editor SQL, DDL, scheda «Info», conteggio righe, esportazione in CSV/JSON/SQL, ricerca nel database, processi, ⌘K.
- **Non** sono disponibili (né per SQL Server né per Oracle): dump e ripristino, gestione utenti, modifica guidata della struttura, importazione CSV, copia fra connessioni (anche trascinando), confronto dati e schemi, query multi-cliente, code Laravel. I menu e i pulsanti relativi non compaiono.

Nell'editor:

- gli script si dividono in batch con righe `GO`, come in SQL Server Management Studio; un errore ferma lo script al batch che lo contiene;
- `SET`, `USE`, tabelle temporanee `#tmp` e transazioni aperte con `BEGIN TRANSACTION` restano attivi fra un'esecuzione e l'altra della stessa scheda;
- per i comandi senza risultato (`UPDATE`, `DELETE`…) il numero di righe indicato è quello dell'**ultima** istruzione del batch;
- **Interrompi** chiude la sessione della scheda: il server ferma la query e annulla una transazione non ancora confermata; `SET` e tabelle temporanee si perdono. La stessa cosa succede quando un risultato supera il limite di righe scelto.

## Oracle

Nel campo **Service name** scrivi il nome del servizio del database (per un pluggable database di solito il suo nome, es. `ORCLPDB1`; chiedilo al DBA se non lo conosci). Le connessioni con SID o con descrittore TNS completo non sono supportate. Il selettore nella barra degli strumenti mostra gli **schemi** (gli utenti che possiedono oggetti, senza quelli di sistema di Oracle).

- Non serve installare nulla sul Mac: Skipper parla direttamente il protocollo di Oracle (versioni 12c e successive).
- Funzioni disponibili e non disponibili: le stesse di [SQL Server](#sql-server).
- Date e orari sono mostrati come `2024-03-05 13:14:15`; gli orari con fuso (`TIMESTAMP WITH TIME ZONE` e `WITH LOCAL TIME ZONE`) sono mostrati **in UTC** (`… +00:00`) e si modificano nello stesso formato. Il fuso della sessione resta quello del Mac, come in SQL Developer: `CURRENT_TIMESTAMP` e i valori predefiniti che lo usano seguono l'ora locale.
- Le colonne `XMLTYPE` sono mostrate come testo nella griglia e nell'esportazione della tabella; in una query scritta a mano vanno convertite (`XMLSERIALIZE(CONTENT colonna AS CLOB)`), altrimenti la query si ferma con un errore che lo suggerisce.
- Nella scheda «Info» le righe stimate e la data delle statistiche vengono dall'ultimo `DBMS_STATS`; le dimensioni sono visibili per il proprio schema (per gli altri serve accesso a `DBA_SEGMENTS`). «Processi» richiede la lettura di `V$SESSION`.

Nell'editor:

- le istruzioni finiscono con `;`; i blocchi PL/SQL (`BEGIN … END;`, `DECLARE`, `CREATE PROCEDURE/FUNCTION/PACKAGE/TRIGGER`) finiscono con una riga che contiene solo `/`, come in SQL\*Plus e SQL Developer;
- **Autocommit** (attivo di default): ogni istruzione riuscita viene confermata subito. Togliendo la spunta le modifiche restano in sospeso: compare **Transazione aperta** con i pulsanti **Commit** e **Rollback** (vanno bene anche `COMMIT` e `ROLLBACK` scritti nell'editor). Finché c'è una transazione aperta le righe toccate restano bloccate per gli altri: non lasciarla aperta su produzione. Chiudendo la scheda le modifiche non confermate vengono annullate;
- **Interrompi** chiude la sessione della scheda e l'editor torna subito utilizzabile. Se l'utente ha il permesso `ALTER SYSTEM`, Skipper chiede anche al server di terminare la sessione; altrimenti il server se ne accorge solo alla fine del comando: un `UPDATE` lungo continua (tenendo bloccate le righe) fino al termine e poi viene annullato.

## S3

Per un archivio S3 (AWS o compatibile: MinIO, Wasabi, Backblaze, Cloudflare R2…) aggiungi una risorsa di tipo **S3 / compatibili (file)**. Vedi [File sul server](091-file.md). Per un broker MQTT, una risorsa di tipo **MQTT (broker)**: vedi [MQTT](101-mqtt.md). Per leggere le serie temporali di InfluxDB 2.x, una risorsa di tipo **InfluxDB 2.x (serie temporali)**: vedi [InfluxDB](102-influxdb.md). Per vedere lo schermo di un PC o di un pannello, una risorsa **Desktop remoto (RDP, Windows)** o **Schermo VNC**: vedi [Desktop remoto](0956-desktop-remoto.md).

- **Endpoint** vuoto per AWS (conta la **Regione**), altrimenti l'indirizzo del servizio (es. `https://minio.example.com:9000`). **Bucket** facoltativo: vuoto per vedere tutti i bucket dell'account. **Path-style** per MinIO e quasi tutti i compatibili (con un indirizzo IP è automatico). **Access key ID** e **Secret access key** sono le credenziali; la secret sta nel Portachiavi come le password.
- Una risorsa S3 su un server SSH passa **sempre** dal tunnel: l'endpoint è quello visto dal server. Per un S3 raggiungibile direttamente dal Mac mettila in un server «Questo computer».

Per i file di un server non serve una risorsa: c'è lo strumento **File** del server (SFTP con la stessa sessione SSH). Un server senza database (un NAS, un file server) è semplicemente un server senza risorse.

## Test, salvataggio, eliminazione

- **Test SSH** (server) e **Test connessione** (risorsa) provano a collegarsi con i dati del form, senza salvarli. Il risultato compare sotto il form e, in breve, nella barra in basso. Un clic sul riepilogo riporta ai dettagli.
- **Salva** memorizza e apre il server o la risorsa.
- **Elimina** su una risorsa la rimuove con la sua password; il server resta. **Elimina server** rimuove il server, **tutte le sue risorse** e le password.

Le **Note** (referenti, orari di manutenzione, particolarità del cliente) si scrivono nel form del server e accettano il Markdown: `**grassetto**`, elenchi con `-`, `codice`, link. Quando ci sono, nell'intestazione del server compare il pulsante **Note**. Anche le risorse hanno le loro note, con il loro pulsante.

Dal **tasto destro** nella barra laterale: **Modifica…** apre il form, **Duplica…** ne apre una copia con le stesse impostazioni e il nome seguito da «(copia)». Duplicando un server si riusa la sua password SSH (le risorse non vengono copiate); duplicando una risorsa si riusa la sua password, e la puoi spostare su un altro server dal campo **Server** (per esempio dalla produzione allo staging). Un server duplicato è sempre privato.

Per chiudere le connessioni: tasto destro su una risorsa connessa → **Disconnetti**, oppure sul server → **Chiudi tutto**, che chiude in un colpo tutto quello che è aperto su quel server: le risorse connesse, Terminale, File e gli altri strumenti, e spegne i suoi tunnel. Il pallino verde si spegne senza dover entrare nel server; la prossima volta il Terminale riparte con un terminale nuovo invece di riaprire le linguette. Se qualcosa non è salvato, Skipper chiede prima conferma. La voce compare quando sul server c'è qualcosa di aperto.

## Panoramica e barra del server

![La Panoramica di un server con le sue risorse](img/server.jpg)

- **Clic** su un server nella barra laterale: torni all'**ultima pagina** che avevi aperto su quel server (il Terminale, i File, una risorsa…), anche dopo un riavvio; la prima volta si apre la sua **Panoramica**, con l'elenco delle risorse. Un altro clic sul server che hai già davanti porta alla Panoramica, che si apre anche dal tasto destro → **Panoramica**. Ogni risorsa si avvia con **Avvia** (o doppio clic): non si connette tutto insieme.
- In cima alla Panoramica la riga **Stato** riassume il [monitoraggio](11-multi-cliente.md#monitoraggio-e-notifiche) del server e delle sue risorse, con il primo motivo di un avviso, **Manutenzione…** e **dettagli in Host**, che apre il [riquadro Monitoraggio](09-server-e-code.md#monitoraggio-del-server).
- La **stella** su una risorsa la rende **predefinita**: un **doppio clic** sul server nella barra laterale la apre direttamente. Senza predefinita il doppio clic apre la Panoramica. Lo stesso dalla barra laterale: tasto destro sulla risorsa → **Imposta come predefinita** (o **Non più predefinita**); la risorsa predefinita ha una piccola stella accanto al nome.
- In alto c'è la **barra del server**: **Panoramica**, le risorse avviate e gli strumenti: per i server SSH [**File**](091-file.md), [**Terminale**](092-terminale.md), [**Host**](09-server-e-code.md#host), [**Laravel**](09-server-e-code.md#laravel) (se c'è un'app Laravel), **Log** e [**Docker**](095-docker.md) (se c'è), poi [**Timeline**](09-server-e-code.md#timeline), [**API**](094-api.md) e [**Tunnel**](0955-tunnel.md); per i server locali solo Timeline e API. Si passa dall'una all'altra senza perdere nulla; la **×** su una risorsa la disconnette e la toglie dalla barra.
- Dentro un database la barra degli strumenti ha **Cerca**, **Code**, **Utenti**, **Processi**, **Replica**, **Dump**…; dentro Redis Chiavi, Memoria, Console…

Nella barra laterale i server sono raggruppati per workspace: un clic sul nome del workspace lo chiude o lo riapre, e Skipper se lo ricorda. Da chiuso mostra quanti server contiene, la fiamma se su uno è attivo sudo senza password e l'avviso del monitor se qualcosa non va; la ricerca e il trascinamento dei dati lo riaprono. I server si espandono con la freccia per mostrare le risorse (pallino verde = connessa). Il pallino verde accanto al server vuol dire che una sua risorsa è connessa o che c'è un terminale aperto; File da solo non lo accende. Restano espansi da soli quelli in uso. Il clic su una risorsa la mostra; il doppio clic la avvia. La ricerca in cima filtra per nome, workspace, host SSH, host del database e tag.

## Dalla versione 1.4

Al primo avvio della versione 1.5 le vecchie connessioni vengono raggruppate in server automaticamente: quelle dello stesso gruppo con lo stesso server SSH (host, porta, utente e autenticazione) e lo stesso flag di produzione diventano risorse di un unico server; quelle senza tunnel finiscono in un server «Questo computer» per gruppo; il vecchio «cliente / gruppo» diventa il workspace; le connessioni SFTP diventano il server stesso. Cronologia delle query, query salvate, preferiti, comandi rapidi del terminale e versioni dei file restano.

Prima della migrazione viene salvata una copia del database locale (`connector.db.bak-1.4`, nella cartella dati di Skipper). Controlla i nomi dei server creati (all'inizio sono il nome del vecchio gruppo o dell'host SSH) e rinominali se serve; se vuoi raggruppare per prodotto, cambia il workspace dei server (es. tutti in «SinLog»).
