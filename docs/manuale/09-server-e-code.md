# Server, code e replica

## Host

**Host** (disponibile con il tunnel SSH) mostra lo stato del server del cliente. Tutto viene letto via SSH senza `sudo` e senza modifiche. Fanno eccezione le [azioni sui servizi](#azioni-sui-servizi), che lanci tu con il tasto destro e che usano sudo.

![Lo stato del server](img/host.jpg)

### Monitoraggio del server

In cima a Host il riquadro **Monitoraggio** raccoglie tutto quello che il [monitoraggio](11-multi-cliente.md#monitoraggio-e-notifiche) sa del server, anche quando il server non risponde in SSH:

- lo **stato dell'ultimo controllo** (a posto, attenzione, problemi) con l'ora e i motivi, gli stessi della scheda nella Dashboard e delle notifiche; «in attesa di conferma» quando l'ultimo controllo non è ancora stato confermato dal successivo;
- le **risorse monitorate** del server con un avviso o un problema (per esempio i job falliti di un database);
- la previsione **«disco pieno fra circa N giorni»** e lo stato del peer [NetBird](11-multi-cliente.md#netbird);
- **Manutenzione…** (o **Termina la manutenzione**) e, se c'è un allarme, il robot per **indagare** con un agente;
- i **grafici** di disco, carico, memoria libera e job in coda delle ultime 24 ore, 7 giorni o 30 giorni;
- gli **Ultimi 30 giorni**, la [heatmap](11-multi-cliente.md#stato-negli-ultimi-30-giorni) ora per ora del server e delle sue risorse monitorate.

Se nessuna risorsa del server è monitorata il riquadro lo dice in una riga: accendi l'occhio su una risorsa nella Panoramica. Sotto ci sono i numeri letti adesso via SSH.

- **Riquadri**: uptime, carico (su 1, 5 e 15 minuti, rapportato al numero di CPU), memoria e swap usati, disco più pieno, servizi in errore. Diventano gialli o rossi con le stesse soglie della [Dashboard](11-multi-cliente.md#dashboard) e delle notifiche (per esempio disco oltre l'85% / 90%). Ogni riquadro apre un'analisi, dopo un riquadro che spiega cosa esegue sul server ([prima di avviare un'analisi](098-sistema-e-servizi.md#prima-di-avviare-un-analisi)): **Uptime** apre [Sistema](098-sistema-e-servizi.md#sistema) (riavvii, aggiornamenti, kernel), **Carico**, **Memoria usata** e **Swap usato** aprono [CPU e memoria](097-cpu-memoria.md), **Disco più pieno** apre lo [spazio su disco](096-spazio-disco.md) e **Servizi in errore** apre la [diagnosi dei servizi](098-sistema-e-servizi.md#diagnosi-dei-servizi).
- **Docker**: sui server con Docker, quanti container sono attivi, unhealthy o in riavvio; un clic apre lo strumento [Docker](095-docker.md).
- **Dischi**: occupazione di ogni filesystem. Un clic su un disco, o sul riquadro **Disco più pieno**, apre [Spazio su disco](096-spazio-disco.md): cosa occupa il disco e cosa si può liberare.
- **Certificati HTTPS**: per ogni sito configurato in Caddy (`/etc/caddy/Caddyfile`), nginx o Apache, la data di scadenza del certificato servito dal server, in giallo sotto i 21 giorni e in rosso sotto i 7. Let's Encrypt rinnova 30 giorni prima: un certificato sotto i 21 giorni vuol dire che il rinnovo automatico non sta funzionando. Lo stesso controllo è nella [dashboard](11-multi-cliente.md#dashboard), e quindi nelle notifiche.
- **Servizi**: i servizi systemd rilevanti per SinLog (MySQL/MariaDB, Redis, PHP, Caddy, nginx/Apache, EMQX, supervisor, cron…) e quelli in errore, con stato, riavvii, memoria e da quanto sono attivi. **mostra tutti** li elenca tutti.
- Si aggiorna ogni 30 secondi (solo mentre la scheda è visibile).

### Azioni sui servizi

**Tasto destro su un servizio** apre il menu delle azioni:

- **Riavvia**, **Ferma** o **Avvia**, secondo lo stato;
- **Ricarica la configurazione**, per i servizi che lo permettono (es. PHP-FPM);
- **Reimposta errori**, per i servizi in errore;
- **Abilita** o **Disabilita all'avvio**, che decide se il servizio parte quando si accende il server, senza avviarlo né fermarlo adesso;
- **Modifica il file dell'unità…**;
- **Log in tempo reale** e **Copia il nome**.

Le stesse azioni sono nel pannello del log di un servizio: lo stato, **Riavvia**, **Ferma**/**Avvia**, **Ricarica** e il resto in **Altro**.

Fermare, riavviare e disabilitare chiedono conferma, e in produzione la chiede ogni azione. In produzione finiscono anche nel [registro](12-sicurezza.md#registro-produzione) e nella [Timeline](#timeline).

Le azioni girano con **sudo** come utente SSH:

- se sudo non chiede la password, per esempio con una regola `NOPASSWD` o con la [modalità brave](103-agenti.md#modalita-brave) attiva, partono subito;
- altrimenti Skipper chiede la **password sudo**. Con **Ricorda per questo server** (selezionata di solito) la salva su questo Mac e dalle azioni successive chiede solo **Touch ID**; senza, la tiene in memoria per 15 minuti. Se è sbagliata, o se è cambiata sul server, la richiede. Si dimentica dal modulo del server: vedi [Touch ID](12-sicurezza.md#touch-id).

### Modificare il file di un servizio

**Modifica il file dell'unità…** apre il file `.service` che systemd usa per quel servizio, con gli eventuali override già attivi.

- **File in `/etc/systemd/system`** (i servizi installati da voi, es. `sinlog-*`): si modifica il file.
- **File installati da un pacchetto** (in `/lib/systemd/system`, es. MySQL, Redis, PHP-FPM): un aggiornamento del pacchetto li sovrascrive. Skipper propone un **override**, `/etc/systemd/system/<servizio>.d/override.conf`, come fa `systemctl edit`. A sinistra c'è l'originale in sola lettura, a destra scrivi solo le righe da cambiare sotto la loro sezione. Per esempio:

  ```
  [Service]
  LimitNOFILE=65535
  ```

  Si può comunque scegliere **Modifica l'originale**.

**Differenze** mostra cosa cambia rispetto alla versione sul server. Il salvataggio fa questi passi:

1. Tiene una copia della versione attuale accanto al file (`….skipper-<data>.bak`, `….connector-<data>.bak` fino alla 1.35; systemd la ignora).
2. Scrive il file con sudo.
3. Esegue `systemctl daemon-reload`.

I pulsanti sono due: **Salva e ricarica** fa solo questo, **Salva, ricarica e riavvia** riavvia anche il servizio, che altrimenti continua con la configurazione vecchia fino al prossimo riavvio. Se `systemd-analyze verify` trova errori nel file, compaiono sotto l'editor.

**Ricarica systemd**, in alto a destra nella tabella dei servizi, esegue `systemctl daemon-reload` da solo. Diventa arancione, con la scritta «File cambiati: ricarica systemd», quando systemd segnala che il file di un servizio è cambiato senza un daemon-reload, per esempio dopo una modifica fatta dal terminale. Quei servizi hanno il badge **da ricaricare**.

### Dal vivo

La sezione **Dal vivo** (sotto i riquadri; si apre con **Apri** e resta aperta le volte successive) disegna un punto ogni 2 secondi:

- **CPU**: uso e attesa del disco (iowait);
- **Memoria usata**: RAM e swap;
- **Rete**: byte al secondo in entrata e in uscita (tutte le interfacce tranne `lo`);
- **Disco**: lettura e scrittura al secondo dei dischi interi.

Passa il puntatore su un grafico per leggere i valori di quel momento. Tiene gli ultimi 10 minuti. Gira un solo comando SSH che legge `/proc`, solo mentre la sezione è aperta e la scheda visibile; **Pausa** lo ferma, e comunque si ferma da solo dopo 30 minuti.

### Log in tempo reale

- **Clic su un servizio**: apre il suo log (`journalctl`) in tempo reale.
- **Log Laravel**: il log dell'applicazione si segue dalla sezione [Laravel](#laravel), con **Log in tempo reale**.

Nel pannello del log: **Sospendi**/**Riprendi**, **Pulisci**, **filtra**, **solo errori** (righe con error, exception, fatal, critical, failed…). Le righe di errore sono in rosso, gli avvisi in giallo. Si parte dalle ultime 300 righe e se ne tengono al massimo 5000.

**notifica gli errori**: mentre il pannello resta aperto, Skipper manda una notifica di macOS quando arrivano nuove righe di errore e Skipper non è in primo piano. Contano i livelli Laravel ERROR, CRITICAL, ALERT ed EMERGENCY, i `PHP Fatal error` e le righe con ERROR, CRITICAL, FATAL o EMERG in maiuscolo. Al massimo una notifica al minuto, con il numero di errori arrivati. Le 300 righe iniziali non contano.

## Laravel

Se il server ha SSH e un **percorso app Laravel** (suo o di una risorsa), la barra del server ha la sezione **Laravel**: raccoglie in un posto solo quello che serve sull'app. In Host resta una riga con lo stato dell'app e **Apri Laravel →**. Con più app sullo stesso server (l'elenco **App Laravel** nel [form del server](02-connessioni.md#creare-un-server), o una risorsa con un altro percorso) scegli quale dal menu in alto: stato e azioni, risorse, log in tempo reale, Artisan e **Rileva dal .env** valgono per l'app scelta.

![La sezione Laravel di un server](img/laravel.jpg)

**Stato e azioni**: i comandi artisan più utili, lanciati nella cartella dell'app:

- in sola lettura: **Scheduler** (`schedule:list`: i comandi pianificati e la prossima esecuzione), **Horizon** (`horizon:status`), **Stato migrazioni** (`migrate:status`) e **About** (versioni, ambiente, driver);
- di manutenzione, con conferma: **Riavvia i worker** (`queue:restart`), **Svuota le cache** (`optimize:clear`), **Pausa Horizon** o **Riprendi Horizon**, **Manutenzione** o **Fine manutenzione** (`down` / `up`). In produzione finiscono nel registro.

Accanto al titolo, lo stato dell'app: **app in manutenzione** e **Horizon attivo**, **in pausa** o **fermo**. Di ogni coppia compare solo il pulsante che serve: con Horizon in pausa c'è **Riprendi Horizon**, con l'app giù **Fine manutenzione**, in verde. Senza Horizon i suoi pulsanti non compaiono. Se lo stato non si riesce a leggere, compaiono tutti. L'output compare sotto i pulsanti. I comandi girano come utente SSH: se un comando ha bisogno di un altro utente (es. `sudo -u www-data`), lancialo dal [Terminale](092-terminale.md#artisan).

**Database e code**: per ogni database e Redis dell'app, i pulsanti **Code e job falliti** e **Migrazioni** (database) o **Code Laravel** (Redis) aprono la risorsa già su quella scheda, connessa come sempre: vedi [Code e job falliti](#code-e-job-falliti), [Migrazioni](#migrazioni) e [Code Laravel](10-redis.md#code-laravel). Se l'app non ha ancora risorse, **Rileva dal .env** le propone.

**Log e strumenti**:

- **Log in tempo reale** segue il file di log più recente dell'app, nel pannello in basso (come i [log dei servizi](#log-in-tempo-reale));
- **Errori Laravel** apre la sezione [Log](#log) con gli errori raggruppati;
- **Artisan…** apre il terminale con l'elenco dei [comandi artisan](092-terminale.md#artisan) dell'app;
- **Rotte (API)** apre lo strumento [API](094-api.md), dove ci sono le rotte dell'app;
- **Rileva dal .env** legge le risorse dal `.env` dell'app ([Dal .env dell'app Laravel](02-connessioni.md#dal-env-dell-app-laravel)).

## Log

**Log** (nella barra del server, con il tunnel SSH) legge i log del server senza seguirli, in sola lettura. Se il server ha più app Laravel, scegli quale dal menu in alto (vale per Errori Laravel e Cerca). Con **Tutte le app** gli Errori Laravel mettono insieme quelli di ogni app, con la colonna **app** e i più frequenti in cima, e Cerca nei log Laravel mostra le righe di ogni app sotto il suo nome.

- **Errori Laravel**: gli errori e gli avvisi dei file di log dell'app (i giornalieri `laravel-AAAA-MM-GG.log`, quelli compressi, `laravel.log`) delle ultime 24 ore, 3, 7, 14 o 30 giorni, **raggruppati**: lo stesso errore con numeri, id ed e-mail diversi conta come uno. Per ogni gruppo: quante volte, il livello, la classe dell'eccezione, la prima e l'ultima volta. Clic su una riga per il punto del codice (`file.php:riga`), un esempio reale, **Cerca nei log** e **Copia**. «senza WARNING» lascia solo gli errori.

  I file si cercano in `storage/logs`; se lì non ce ne sono, nella cartella sotto `storage` con i `laravel*.log` più recenti (es. `storage/app/public/logs`). In alto compaiono la cartella e i file letti, con la dimensione (passa il puntatore per l'elenco). Valgono solo le righe del periodo, secondo l'orologio del server.
- **Cerca**: un testo (o una regex) nei log Laravel, nei log di Caddy (`/var/log/caddy`), nell'access log o nell'error log di nginx, o nel journal di un servizio, negli ultimi giorni, dalla riga più recente. Con il campo vuoto mostra le ultime righe. Le righe di errore sono in rosso e il testo cercato è evidenziato.
  Le richieste di Caddy compaiono in una riga corta (ora, stato, metodo, sito e percorso, durata, IP), senza header, cookie e token.
- **Web server**: dalle ultime 1000, 5000 o 20.000 richieste dell'access log, la quota di risposte 2xx, 3xx, 4xx e 5xx, i percorsi con errori 5xx, i più lenti e i più richiesti. Gli id numerici nei percorsi diventano `{id}`. Il log viene da **Caddy** (i file in `/var/log/caddy`, anche ruotati e compressi; se non ci sono, `journalctl -u caddy`); se Caddy non c'è, da nginx. Con più siti sullo stesso Caddy compare l'elenco dei siti e ogni percorso porta il suo. Le connessioni lunghe oltre 5 minuti (websocket) non contano per i tempi. Con nginx, i più lenti solo se il formato del log ha il tempo di risposta.

Caddy scrive l'access log solo se il sito ha la direttiva `log` con un file di output, in JSON o nel formato `console`: vanno bene entrambi. I file di Caddy sono spesso leggibili solo dall'utente `caddy` (permessi `600`), quelli di nginx solo dal gruppo `adm`. Se l'utente SSH non li può leggere, Skipper lo dice e mostra i permessi del file. Per renderli leggibili hai due strade:

- nel Caddyfile, imposta i permessi del file (Caddy 2.8 o successivo) e metti l'utente SSH nel gruppo `caddy`:

  ```
  log {
      output file /var/log/caddy/sinlog.log {
          mode 0640
      }
  }
  ```

- oppure dai il permesso di lettura con le ACL, anche per i file che verranno creati:

  ```
  sudo setfacl -m u:deploy:rx -d -m u:deploy:r /var/log/caddy
  sudo setfacl -m u:deploy:r /var/log/caddy/*.log
  ```

Una lettura dura al massimo 50 secondi. Di ogni file si leggono solo gli ultimi 300 MB, e le righe oltre i 4000 caratteri vengono tagliate. Se ci vuole più di qualche secondo compaiono i secondi passati.

**✨ Analizza**, nella barra dei log in diretta (journal, log di Laravel, container Docker), manda al Claude Code del Mac le ultime 400 righe mostrate (con il filtro e «solo errori», se attivi) e risponde nel pannello dell'Assistente con gli errori raggruppati, la causa probabile e i comandi per verificare. Lo stesso pulsante c'è su ogni errore di **Esplora i log** e sulle righe trovate da una ricerca. Vedi [Assistente](104-assistente.md#log).

## Timeline

**Timeline** (nella barra di ogni server) mette in ordine, dal più recente, quello che è successo sul server nelle ultime 6 ore, 24 ore, 3, 7 o 30 giorni:

- **Modifiche** dal [registro produzione](12-sicurezza.md#registro-produzione) (query, file, Redis, copie, comandi), in rosso quelle fallite;
- **Agenti** e **Brave**: chiamate, modifiche proposte, comandi, attivazione e revoca di sudo;
- **Monitoraggio**: quando il server o una risorsa è passato a problemi, attenzione o di nuovo a posto;
- **Indagini**: aperte e ogni passo della loro storia, comprese le note dell'agente;
- **Manutenzione**: inizio e fine;
- **Commit**: i commit dell'app nel periodo (`git log` nella cartella dell'app del server e delle risorse), utili per capire se un problema è cominciato dopo un rilascio. Si spengono con «commit git».

Le pastiglie in alto mostrano quanti eventi ci sono per tipo e li nascondono con un clic; **Filtra** cerca nel testo. Clic su un evento per il dettaglio completo.

## Code e job falliti

**Code e job falliti** compare quando il database ha le tabelle Laravel `jobs` / `failed_jobs`.

![Code e job falliti](img/code.jpg)

- **Riquadri**: job in coda (in rosso oltre 1000), job falliti, falliti nelle ultime 24 ore.
- **Code**: job per coda, quanti in corso, il più vecchio.
- **Falliti per job**: quanti job falliti per classe; puoi filtrare l'elenco su una classe.
- **Elenco dei job falliti** (100 per pagina): clic su una riga per vedere l'eccezione completa e il payload.

Azioni sui job selezionati:

- **Riprova**: rimette i job in coda (tentativi azzerati) e li toglie dai falliti, come `php artisan queue:retry`. Funziona per i job della coda «database»; per gli altri (es. Redis) usa `queue:retry` sul server.
- **Elimina**: cancella i job falliti, come `queue:forget`.

Per le code Laravel su Redis vedi [Redis → Code Laravel](10-redis.md#code-laravel).

**✨ Analizza**, sull'eccezione del job fallito selezionato, chiede al Claude Code del Mac la causa probabile e cosa controllare prima di riprovarlo; riceve l'eccezione e l'inizio del payload, con i dati personali mascherati. Vedi [Assistente](104-assistente.md#log).

## Migrazioni

Nei database con la tabella `migrations` di Laravel la barra degli strumenti ha **Migrazioni**: le migrazioni eseguite raggruppate per **batch** (in cima l'ultimo, quello che annullerebbe `migrate:rollback`) e, se c'è il percorso app Laravel, quelle **da eseguire**: i file in `database/migrations` che non sono ancora nella tabella. Utile dopo un deploy per capire se manca un `migrate`. Skipper non esegue migrazioni: per vedere l'SQL che girerebbe c'è il comando `php artisan migrate --pretend` da copiare nel terminale.

## Replica

**Replica** (solo MySQL) mostra per ogni canale: sorgente, stato dei thread IO e SQL, ritardo in secondi ed eventuale errore, più l'output completo. Rosso se un thread è fermo o c'è un errore, giallo se il ritardo supera 5 minuti. Si aggiorna ogni 10 secondi.

Se il server non è una replica lo segnala; se l'utente non ha il privilegio `REPLICATION CLIENT` viene indicato nel messaggio.

## Processi

**Processi** elenca le query in esecuzione sul server in quel momento; il pulsante accanto al titolo aggiorna l'elenco.
