# Docker

Sui server con Docker la barra del server ha anche lo strumento **Docker**: i container raggruppati per progetto compose, il loro log in tempo reale, i dettagli e le azioni di base (avvia, ferma, riavvia…), come un Docker Desktop del server.

![I container di un server](img/docker.jpg)

Skipper usa il comando `docker` via SSH, come l'utente del tunnel. Quell'utente deve far parte del gruppo **docker** sul server, altrimenti Skipper lo dice e suggerisce il comando (`sudo usermod -aG docker <utente>`, poi una nuova connessione). Non serve sudo.

## Quando compare

La scheda **Docker** compare da sola sui server dove Skipper ha trovato Docker:

- quando apri **Host** (la panoramica controlla anche Docker);
- quando il [monitoraggio](11-multi-cliente.md#dashboard) controlla il server;
- quando apri File, Terminale, Host o Log di un server mai controllato: Skipper verifica una volta se c'è Docker, sulla connessione già aperta.

Un server dove Docker non c'era viene ricontrollato dopo un giorno, così la scheda compare anche se Docker viene installato in seguito. Docker si apre anche dal tasto destro sul server nella barra laterale e dalla Panoramica del server.

Docker c'è anche su **Questo Mac**, per i container di Docker Desktop o OrbStack: vedi [Questo Mac → Docker](093-questo-mac.md#docker).

In **Host** una riga riassume i container (quanti attivi, quanti unhealthy o in riavvio); un clic apre Docker.

## Container

I container sono raggruppati per **progetto compose** (anche gli stack creati da Portainer, che usano compose), poi quelli **senza progetto**. Per ogni container: il servizio compose e il nome, lo stato, l'immagine, le porte pubblicate, **CPU** e **memoria** dal vivo, i riavvii e da quanto è attivo.

- **Stato**: verde se gira (con «healthy» se ha un healthcheck che passa), rosso se è **unhealthy**, fermo con un codice d'uscita diverso da 0 o ucciso per memoria esaurita (**OOM**), giallo se si sta riavviando o è in avvio, grigio se è fermo normalmente.
- Sopra la tabella lo spazio occupato da immagini, container, volumi e cache di build, con quanto si potrebbe recuperare. Su server con molte immagini Docker ci mette qualche secondo, quindi si calcola all'apertura e con il pulsante **Aggiorna**, non a ogni aggiornamento automatico.
- **filtra** cerca in nomi, immagini, progetti, porte e stato. Un clic sull'intestazione di un progetto lo chiude o lo riapre.
- Si aggiorna ogni 30 secondi, solo mentre la scheda è visibile. CPU e memoria arrivano da `docker stats` ogni 2 secondi circa, anche loro solo con la scheda visibile. La CPU è in percentuale di un core: un container che usa due core segna 200%.

Le colonne si allargano trascinando il bordo dell'intestazione.

### Log, statistiche e dettagli

Un clic su un container apre in basso il suo **log in tempo reale** (`docker logs -f`, con le ultime 300 righe), con gli stessi strumenti del [log dei servizi](09-server-e-code.md#log-in-tempo-reale): sospendi, filtra, solo errori, notifica degli errori. Nella barra del log ci sono lo stato e i pulsanti del container.

**Statistiche** mostra i grafici degli ultimi minuti: CPU, memoria, rete ricevuta e inviata, disco letto e scritto (al secondo). Partono quando apri la scheda Docker, quindi all'inizio coprono pochi secondi.

**Dettagli** mostra quello che dice `docker inspect`: comando, politica di riavvio, quando è partito o si è fermato (e perché), volumi e cartelle montate, reti con l'indirizzo IP, porte, label e variabili d'ambiente. I valori delle variabili sono nascosti finché non premi **mostra i valori**, perché spesso contengono password.

Il pannello in basso si ridimensiona trascinando il bordo superiore.

### Azioni

Con il **tasto destro** su un container, o dai pulsanti nel pannello del log:

- **Riavvia**, **Ferma**, **Avvia**;
- **Metti in pausa** e **Riprendi** (i processi vengono congelati, non fermati);
- **Termina (kill)**: SIGKILL immediato, per un container che non si ferma;
- **Elimina…**, solo per i container fermi: i volumi con nome restano, il resto del contenuto del container si perde;
- **Shell nel container**: apre il [Terminale](092-terminale.md) del server con `docker exec -it … bash` (o `sh` se l'immagine non ha bash);
- **Copia il nome** e **Copia l'id**.

Ferma, Riavvia, Pausa, Kill ed Elimina chiedono conferma. Sui server di **produzione** ogni azione chiede conferma e finisce nel [registro produzione](12-sicurezza.md#registro-produzione) e nella Timeline.

### Progetti

Il tasto destro sull'intestazione di un progetto, o il suo pulsante **Azioni**, comanda tutti i suoi container insieme: **Riavvia** e **Ferma** quelli attivi, **Avvia i fermi**. Skipper agisce sui container del progetto, non sul file compose: funziona anche per gli stack di Portainer e quando il file non è sul server, ma non segue l'ordine di `depends_on`. Per un riavvio ordinato usa `docker compose` nel Terminale.

## Immagini, volumi e reti

Le sotto-schede **Immagini**, **Volumi** e **Reti** elencano quello che c'è sul server e, per ognuno, **quali container lo usano** (anche fermi). **solo non usati** mostra quello che nessun container usa; anche il filtro in alto vale qui.

- **Immagini**: nome e tag (o «senza tag», le immagini rimaste senza nome dopo una build o un pull più recente), id, dimensione, quando è stata creata.
- **Volumi**: nome (i volumi **anonimi**, creati senza nome, hanno un id lungo), progetto compose, percorso sul server. **Calcola le dimensioni** chiede a Docker quanto occupa ogni volume: Docker li misura uno per uno, può volerci qualche decina di secondi.
- **Reti**: nome, driver e container collegati. `bridge`, `host` e `none` sono di Docker e non si eliminano.

Il cestino elimina un'immagine, un volume o una rete **solo se nessun container lo usa**: Skipper non forza mai, e se serve Docker rifiuta con il suo messaggio. Prima si elimina il container (fermo), poi quello che usava.

Eliminare un **volume** cancella i suoi dati per sempre. Sui server di **produzione** Skipper chiede di scrivere il nome del server per confermare.

## Pulizia

**Pulizia** raccoglie i `docker … prune`, con lo spazio occupato e quello recuperabile:

| Pulizia | Comando | Cosa elimina |
| --- | --- | --- |
| Container fermi | `docker container prune` | tutti i container fermi (i volumi con nome restano) |
| Immagini senza tag | `docker image prune` | solo le immagini senza nome (dangling) |
| Immagini non usate | `docker image prune -a` | tutte le immagini che nessun container usa, anche con un nome; chiede una seconda conferma |
| Volumi anonimi non usati | `docker volume prune` | solo i volumi anonimi non usati: quelli con nome (database, upload…) restano. Solo con Docker 23 o successivo: prima eliminava anche i volumi con nome, quindi su Docker più vecchi la pulizia è disattivata e i volumi anonimi si eliminano uno per uno |
| Reti non usate | `docker network prune` | le reti che nessun container usa |
| Cache di build | `docker builder prune` | la cache di `docker build` |

Skipper non usa mai `docker volume prune -a` né `docker system prune`. Alla fine dice quanto spazio è stato liberato. In produzione ogni pulizia chiede conferma (quella dei volumi con il nome del server) e finisce nel registro.

## Monitoraggio

Il [monitoraggio](11-multi-cliente.md#dashboard) del server controlla anche i container e porta il server in **Problemi** quando:

- un container in esecuzione è **unhealthy** (il suo healthcheck fallisce);
- un container **si riavvia di continuo** (stato «restarting», oppure ripartito da meno di 5 minuti dopo almeno 3 riavvii);
- un container è stato **fermato per memoria esaurita** (OOM);
- un container con `restart: on-failure` è **uscito con un errore** e Docker ha smesso di riavviarlo.

Un container fermo normalmente non è un problema, anche se ha `restart: always` o `unless-stopped`: spesso è fermo apposta (anche da Skipper). Il primo controllo dopo l'aggiornamento prende lo stato com'è, senza notifiche: i container già in difficoltà risultano nella Dashboard ma non arrivano come problemi nuovi.

## Agenti

Gli [agenti](103-agenti.md#cosa-puo-fare-l-agente) leggono Docker con due strumenti in sola lettura: `docker_status` (container, stato, porte, riavvii, spazio, problemi; mai le variabili d'ambiente) e `docker_logs` (le ultime righe del log di un container, con password e dati personali mascherati). Non possono avviare, fermare né eliminare nulla.
