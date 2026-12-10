# Produzione e sicurezza

## Connessioni di produzione

Una connessione segnata **di produzione** si riconosce dalla striscia rossa in cima e dal badge PRODUZIONE nell'intestazione; negli elenchi per scegliere una destinazione (copie, confronti, query multi-server) è segnata **PROD**. In produzione Skipper chiede conferma, o una conferma rinforzata, prima di ogni azione che cambia o cancella dati:

| Azione | Conferma |
|---|---|
| Modifiche ai dati dalla griglia | anteprima SQL evidenziata in rosso |
| `DROP`, `TRUNCATE`, `ALTER`, `RENAME`, `GRANT`, `REVOKE`, `DELETE`/`UPDATE` senza WHERE nell'editor | conferma esplicita |
| Modifica della struttura di una tabella | riscrivere il nome della tabella |
| Ripristino di un dump | riscrivere il nome della connessione |
| Import con svuotamento della tabella | riscrivere il nome della tabella |
| Eliminazione di un utente | riscrivere il nome della connessione |
| Ricerca «contiene» in tutte le tabelle | conferma (pesa sul server) |
| Qualsiasi scrittura su Redis | il comando viene mostrato prima dell'esecuzione |
| Azioni Redis su un pattern, import di chiavi | riscrivere il nome della connessione |
| Terminale | conferma all'apertura (una volta per sessione), per i comandi rapidi e per incollare più righe |
| File: caricare, creare, spostare, rinominare, cambiare i permessi, salvare | conferma |
| Servizi (anche `daemon-reload`), container Docker, Artisan, Git, richieste API che scrivono, Procedure | conferma |
| Rimozione dei volumi Docker | riscrivere il nome del server |

Tutte le conferme di produzione hanno lo stesso aspetto: il titolo comincia con **PRODUZIONE —**, il testo dice su quale server o connessione stai agendo e il pulsante è rosso. Quando va riscritto un nome, si scrive in un unico passo: con un nome diverso Skipper lo dice e non fa nulla.

Le conferme servono a fermarti un attimo prima di un errore, non sostituiscono l'attenzione: leggi sempre l'anteprima.

## Risorse in sola lettura

Una risorsa (database, Redis, broker MQTT) può essere segnata **Sola lettura** in Modifica risorsa. Serve per le **repliche**, come quelle sul server delle repliche: una scrittura sullo slave interrompe la replica.

Su una risorsa in sola lettura Skipper **rifiuta** ogni modifica, prima di eseguirla: query che non sono di lettura nell'editor, modifiche dalla griglia e dal confronto dati, struttura, utenti, import, ripristini, copie che la hanno come destinazione, job falliti riprovati o eliminati, comandi Redis che scrivono (anche dalla console), pubblicazioni MQTT. Gli [agenti](103-agenti.md) la vedono come `readOnly` e non possono proporre modifiche su di essa. Le letture funzionano come sempre.

La risorsa ha un lucchetto nella barra laterale e il badge «sola lettura» nella Panoramica del server. La scelta viaggia con il server condiviso con il team. Per modificare comunque, togli la spunta in Modifica risorsa.

## Registro produzione

**Registro produzione** (nella barra laterale o da ⌘K) elenca le modifiche fatte **da questo computer** sulle connessioni di produzione, dalla più recente:

- query che non sono di sola lettura (anche quelle finite in errore) e modifiche dalla griglia;
- modifiche della struttura, utenti e permessi, import CSV, ripristini, copie verso la produzione;
- job falliti riprovati o eliminati, comandi Redis che scrivono, azioni su più chiavi;
- file salvati, caricati, eliminati, rinominati o spostati, permessi cambiati;
- chiamate [API](094-api.md) che possono modificare dati (POST, PUT, PATCH, DELETE…), con l'esito;
- comandi su più server e apertura del terminale. Quello che scrivi nel terminale non viene registrato.

Clic su una riga per vederla per intero, con l'eventuale errore. Si filtra per connessione o per testo. Le password scritte nelle query vengono oscurate come nella cronologia. Il registro resta su questo computer, non viene condiviso con il team, e tiene gli ultimi 180 giorni.

### Annullare una modifica

Sulle connessioni di produzione, prima di un `UPDATE` o un `DELETE` Skipper **salva le righe che sta per toccare**, lette per chiave primaria:

- modifiche ed eliminazioni dalla **griglia** (e dal confronto dati);
- `UPDATE` e `DELETE` su una tabella sola scritti nell'**editor SQL**, anche più di uno insieme;
- le [modifiche proposte dagli agenti](103-agenti.md#modifiche-proposte) e approvate.

Le voci annullabili del registro hanno una freccia azzurra. Apri la voce e premi **Annulla questa modifica…**: Skipper mostra le istruzioni che riportano le righe come prima (UPDATE per quelle ancora presenti, INSERT per quelle eliminate) e, dopo la conferma, le esegue in una transazione. Il ripristino finisce a sua volta nel registro.

Non sono annullabili, e la voce del registro lo dice: tabelle senza chiave primaria, istruzioni con JOIN, sottoquery, ORDER BY o LIMIT, `INSERT` e modifiche che toccano più di 5000 righe o più di 5 MB di dati. Le copie delle righe contengono dati dei clienti: restano su questo computer **30 giorni**, poi vengono cancellate.

> [!WARNING]
> Il ripristino rimette i valori di **allora**: se dopo la tua modifica qualcuno ha cambiato di nuovo quelle righe, quei cambiamenti vengono sovrascritti. Su SQL Server e Oracle reinserire una riga con una colonna IDENTITY può essere rifiutato dal database.

## Password e segreti

- Le password dei database e quelle SSH, i token di [ntfy](11-multi-cliente.md#ntfy) e di [NetBird](11-multi-cliente.md#netbird) e la password sudo ricordata stanno in una **cassaforte cifrata** su questo Mac (AES-256), la cui chiave è nel **Portachiavi di macOS**: una sola voce, «it.sintattica.connector · vault:key». Mai in file di configurazione in chiaro. Così dopo un aggiornamento macOS chiede l'accesso **una volta sola**, non una per password. Le password salvate con le versioni precedenti passano nella cassaforte da sole la prima volta che servono.
- Le credenziali di siti e servizi salvate in [Password](0936-password.md) stanno nella stessa cassaforte, solo su questo Mac: per mostrarle, copiarle o compilarle serve Touch ID, poi restano sbloccate per qualche minuto.
- Le [connessioni condivise con il team](021-team.md) viaggiano e restano sul server **cifrate** (AES-256-GCM) con una chiave ricavata dalla passphrase del team (Argon2id). Sul server non c'è nulla in chiaro. Su ogni computer resta solo la chiave, nel Portachiavi; la passphrase non viene salvata.
- La gestione utenti non salva le password nella cronologia e le maschera in anteprima e nei messaggi d'errore. Su PostgreSQL la password viene inviata come hash SCRAM-SHA-256, quindi non compare nemmeno nei log del server.
- Dump e ripristini passano la password del database senza scriverla nei comandi eseguiti sul server.
- La **password sudo** chiesta dalle [azioni sui servizi](09-server-e-code.md#azioni-sui-servizi): con **Ricorda per questo server** (selezionata di solito) va nella cassaforte, solo su questo Mac e mai nell'archivio del team, e ogni azione con sudo chiede poi **Touch ID**. Senza Ricorda resta solo in memoria per 15 minuti. Se la password cambia sul server, quella salvata viene tolta e richiesta. Si dimentica dal modulo del server (**Dimentica**) o eliminando il server. Passa a sudo sul suo input, non sulla riga di comando.
- Nella **cronologia dell'editor SQL** le password scritte a mano nelle query (`IDENTIFIED BY '…'`, `PASSWORD '…'`, `SET PASSWORD`, password di replica e delle stringhe di connessione) vengono oscurate prima del salvataggio, anche nei messaggi d'errore.

> [!WARNING]
> Le **query salvate** con <kbd>⌘</kbd> <kbd>S</kbd> restano esattamente come le scrivi: non salvarci password.

## Touch ID

Con **Blocca Skipper con Touch ID** (in [Impostazioni](14-impostazioni.md#touch-id), attivo di solito) la finestra di Skipper si copre all'avvio e quando lo schermo del Mac si blocca; si torna all'app con **Touch ID**. Mentre è coperta non riceve né clic né tasti.

- Al ritorno la richiesta parte da sola quando la finestra è in primo piano. Se hai appena sbloccato il Mac con Touch ID (nell'ultimo minuto) di solito non serve un secondo tocco.
- È un blocco della **finestra**: il monitoraggio, le notifiche, la sincronizzazione del team, gli agenti e i lavori in corso continuano anche con lo schermo bloccato.
- Disattivarlo chiede Touch ID.
- Se Touch ID non è utilizzabile (Mac chiuso con monitor esterno, senza Magic Keyboard con Touch ID) la finestra non si blocca: davanti c'è già il login del Mac, e digitare la password a ogni ritorno sarebbe peggio di prima. In quel caso anche le azioni con la password sudo salvata chiedono la password del Mac, ma al massimo una volta ogni 15 minuti per server.

Touch ID è chiesto anche, a prescindere da questa impostazione:

- per ogni azione con sudo che usa una password sudo salvata (vedi sopra);
- per mostrare, copiare o compilare le [password salvate](0936-password.md#sblocco-con-touch-id), che poi restano sbloccate per qualche minuto;
- per attivare o prolungare la [modalità brave](103-agenti.md#modalita-brave) con la password salvata, e per i comandi pericolosi degli agenti quando **Conferma con Touch ID** è attiva.

Annullare Touch ID annulla l'azione: Skipper non ripiega su altro.

## Collegamenti sicuri

- I database dei clienti si raggiungono solo attraverso **NetBird + SSH**: il traffico è sempre cifrato e i database non sono esposti.
- Alla prima connessione a un server Skipper mostra l'impronta della sua chiave SSH e la salva in `~/.ssh/known_hosts` solo se la accetti. Se la chiave di un server noto cambia, la connessione viene rifiutata: può trattarsi di un server reinstallato, ma anche di un tentativo di intercettazione. Verifica prima di procedere.

## Blocchi di rete del Mac

I [blocchi](093-questo-mac.md#blocchi) di Questo Mac → Connessioni usano pf, il firewall di macOS:

- Le regole stanno in un'area tutta loro (l'anchor `com.apple/250.Connector`), che il `/etc/pf.conf` di macOS legge già: Skipper **non modifica** `/etc/pf.conf` né le regole di altri programmi (VPN come GlobalProtect o OpenVPN). Contiene solo regole di blocco, mai di passaggio, quindi non può aprire niente che un altro firewall chiude.
- pf viene acceso con un «gettone» (`pfctl -E`) e spento restituendolo (`pfctl -X`): se pf era già acceso per un altro programma, resta acceso.
- Le regole sono generate solo da valori controllati (nomi di host, indirizzi, porte); le note non ci finiscono. Gli script che girano come amministratore ricevono regole e percorsi codificati, mai inseriti come testo nel comando.
- La password dell'amministratore passa a `sudo` per una sola operazione e non viene salvata. Gli agenti e gli strumenti MCP non possono applicare né togliere blocchi.
- I limiti di banda usano dummynet, il limitatore di pf: Skipper crea le sue «pipe» con numeri da 51000 a 51199 (`dnctl`) e tocca solo quelle.
- File sul Mac: la cartella `/Library/Application Support/Connector` (regole, limiti e gettone), e, solo con **Mantieni dopo il riavvio**, `/Library/LaunchDaemons/it.sintattica.connector.pf.plist`. Il blocco in entrata per app usa il firewall delle applicazioni di macOS (`socketfilterfw`), che Skipper accende se serve e rispegne quando non blocca più nessuna app; le app sbloccate restano nell'elenco del firewall come «consentite» (Skipper non toglie voci che potevano essere tue).

Per togliere tutto a mano, dal Terminale:

```
sudo pfctl -a com.apple/250.Connector -F all
for n in $(sudo dnctl list | sed -n 's/^\(51[01][0-9][0-9]\):.*/\1/p'); do sudo dnctl pipe delete $n; done
sudo launchctl bootout system/it.sintattica.connector.pf
sudo rm -f /Library/LaunchDaemons/it.sintattica.connector.pf.plist
sudo rm -rf "/Library/Application Support/Connector"
```

## Cosa Skipper non fa sui server

- Il monitoraggio (Host, log, dashboard) è in **sola lettura**: nessun `sudo`, nessuna modifica. Le uniche eccezioni sono le [azioni sui servizi](09-server-e-code.md#azioni-sui-servizi) che lanci tu da Host (avvia, ferma, riavvia, modifica del file dell'unità). Chiedono conferma, usano sudo e in produzione finiscono nel registro.
- La query multi-server accetta solo letture e le esegue in transazioni di sola lettura.
- Gli [agenti](103-agenti.md) (OpenCode, Codex, Claude Code) avviati da Skipper leggono le risorse solo con strumenti di lettura, con i dati personali mascherati; l'accesso è spento finché non lo attivi per il server.
- Eccezione voluta: [Claude Code del Mac](103-agenti.md#claude-code-del-mac) lancia comandi sul server tramite Skipper, con l'accesso degli agenti. Ogni comando che non è una lettura va approvato e tutto finisce nel registro. Per le emergenze la [modalità brave](103-agenti.md#modalita-brave) permette anche sudo senza password, per un tempo limitato e con la password sudo (o con Touch ID, se è salvata). È spenta finché non la attivi per il server.
- Il confronto schemi propone uno script ma **non lo esegue mai**.
- Le operazioni Redis su molte chiavi usano `SCAN` e blocchi piccoli con pause, per non bloccare Redis; `KEYS` e `FLUSH` in console chiedono sempre conferma.
