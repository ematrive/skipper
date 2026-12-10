# Redis

Una connessione Redis ha la stessa impostazione di quelle SQL: a sinistra nella barra degli strumenti il **DB**, poi le schede **Chiavi**, **Memoria**, **Code Laravel** (se ci sono code), **Pub/Sub**, **Console**, **Server**, **Monitor** e **Host** (con il tunnel SSH).

> [!NOTE]
> In produzione **ogni scrittura** (modifica di un valore, nuova chiave, TTL, eliminazione…) mostra il comando e chiede conferma prima di eseguirlo.

## Scegliere il DB

Il menu **DB** mostra i database di Redis con il numero di chiavi di ognuno e si può cambiare in qualsiasi momento: chiavi, memoria, code e console passano al nuovo DB. Ogni volta che apri la connessione si riparte dal **DB iniziale** indicato nella connessione. Anche `SELECT n` scritto in console cambia DB.

## Chiavi

![Il browser delle chiavi con un valore JSON](img/redis-chiavi.jpg)

### Trovare le chiavi

- Nel campo in alto scrivi un **pattern** (es. `laravel:*`, `sinlog:job:*`) e scegli eventualmente il **tipo** (string, hash, list, set, zset, stream). Premi <kbd>Invio</kbd>.
- Le chiavi vengono lette con `SCAN`, a blocchi di 1000, senza bloccare Redis. **Carica altre chiavi** prosegue; il contatore ha un «+» finché la scansione non è completa.
- Il pulsante **Albero / Elenco** raggruppa le chiavi in cartelle usando il separatore `:`.
- La colonna delle chiavi si allarga **trascinando il suo bordo destro** (tra 220 e 800 pixel); doppio clic per tornare alla larghezza iniziale.

Pulsanti accanto alla ricerca: **ricarica**, **albero/elenco**, **Nuova chiave**, **Azioni sul pattern** (la bacchetta) e **Importa chiavi da un file .jsonl**.

### Intestazione della chiave

Tipo, nome (con il pulsante per copiarlo), **TTL** (clic per impostare la scadenza; vuoto = nessuna scadenza), **Rinomina** (rifiuta se il nuovo nome esiste già), **Ricarica**, **Elimina**. Sotto: dimensione o numero di elementi, memoria occupata, encoding.

L'eliminazione usa `UNLINK`, che libera la memoria in background senza bloccare Redis anche su chiavi enormi.

### Valori stringa: JSON, PHP, testo

- **Albero**: per il JSON, una vista navigabile. Passando il mouse su una riga puoi **copiare il percorso** (es. `$.ordini[1].città`) o il **valore**.
- **JSON**: il testo formattato, modificabile. **Salva** (o <kbd>⌘</kbd> <kbd>S</kbd>) riscrive il valore mantenendo il TTL. I numeri restano scritti esattamente come sono.
- **PHP**: i valori serializzati da PHP/Laravel (cache, sessioni) mostrati ad albero, in sola lettura, con **copia come JSON**.
- **Testo**: il valore così com'è.

I valori binari e quelli oltre 1 MB sono in sola lettura (viene caricato solo il primo MB).

### Cercare dentro un valore

Sopra il valore c'è la barra di ricerca (<kbd>⌘</kbd> <kbd>F</kbd>):

- in **Albero** e **PHP** restano visibili solo i campi che contengono il testo e i rami che portano a loro;
- in **JSON** e **Testo** tutte le occorrenze sono evidenziate, con «n di m» e ↑/↓ (o <kbd>Invio</kbd> / <kbd>⇧</kbd> <kbd>Invio</kbd>) per scorrerle;
- **Aa** distingue maiuscole e minuscole.

### Hash, list, set, zset, stream

- Gli elementi sono mostrati a pagine di 200; un clic su una riga apre l'anteprima del valore in basso (ad albero se è JSON o PHP).
- **Aggiungi**, e passando il mouse su una riga **Modifica** ed **Elimina**.
- Nelle liste puoi aggiungere in fondo (`RPUSH`) o in testa (`LPUSH`); l'eliminazione toglie la prima occorrenza di quel valore.

**Cercare in tutta la chiave**: scrivi nella barra sopra la tabella e premi <kbd>Invio</kbd>. La ricerca scorre **tutta** la chiave sul server (non solo i 200 elementi caricati), nei nomi dei campi e nei valori. La tabella mostra solo gli elementi trovati («N elementi trovati su M analizzati»), che puoi modificare ed eliminare. Si ferma a 500 risultati o dopo 20 secondi e lo segnala. **mostra tutti gli elementi** torna all'elenco normale.

## Azioni sul pattern

La **bacchetta** accanto alla ricerca agisce su **tutte le chiavi** che rispettano il pattern:

- **Esporta su file (.jsonl)** (reimportabile con «Importa chiavi»);
- **Copia in un'altra istanza o DB**, lasciando o sovrascrivendo le chiavi già presenti;
- **Imposta scadenza (TTL)** / **Rimuovi scadenza**;
- **Elimina** (con `UNLINK`).

Protezioni:

- prima di avviare vedi **quante chiavi** sono coinvolte e un elenco di esempio;
- il pattern `*` (tutte le chiavi) va confermato esplicitamente;
- in produzione, e sempre per eliminare con `*`, devi riscrivere il nome della connessione;
- le chiavi vengono elaborate a blocchi di 500 con brevi pause, per non rallentare Redis; l'operazione si può **annullare** dal pannello attività.

## Memoria

Analizza quali chiavi occupano memoria. Scegli un pattern (vuoto = tutte) e quante chiavi esaminare al massimo, poi **Analizza**. **Ferma** interrompe e mostra il report parziale. In produzione chiede conferma.

Il report mostra chiavi analizzate, memoria totale, chiavi senza scadenza e la tabella **Per prefisso** (ordinabile per memoria, numero di chiavi, chiavi senza TTL), più le **Chiavi più grandi**: un clic apre la chiave.

![Analisi della memoria per prefisso](img/redis-memoria.jpg)

## Code Laravel

Compare quando il DB contiene code Laravel; si apre anche dalla sezione [Laravel](09-server-e-code.md#laravel) del server. Per ogni coda vedi i job **in attesa**, **in esecuzione** e **ritardati**. Clic su un job per vedere il comando PHP ad albero e il payload; **Elimina job** lo toglie dalla coda (non verrà eseguito).

I job falliti delle code Redis restano nella tabella `failed_jobs` del database MySQL: vedi [Code e job falliti](09-server-e-code.md#code-e-job-falliti).

## Pub/Sub

- **Canali attivi** con il numero di iscritti.
- Scrivi uno o più canali o pattern (es. `events notifications:*`) e premi **Iscriviti** per vedere i messaggi in arrivo, con pausa, filtro e pulizia. L'ascolto si ferma da solo dopo un'ora.
- **Pubblica** invia un messaggio e mostra quanti iscritti l'hanno ricevuto. In produzione chiede conferma.

## Console

Comandi come in `redis-cli` (virgolette per gli argomenti con spazi). ↑/↓ scorrono la cronologia, <kbd>Ctrl</kbd> <kbd>L</kbd> pulisce.

- I comandi che modificano dati chiedono conferma in produzione; `KEYS` e `FLUSHDB`/`FLUSHALL` chiedono sempre conferma.
- Non sono disponibili: `SUBSCRIBE` (usa Pub/Sub), `MONITOR` (usa Monitor), i comandi bloccanti (`BLPOP`, `BRPOP`, `WAIT`…) e quelli che gestiscono la connessione (`AUTH`, `QUIT`…).

> [!TIP]
> Al posto di `KEYS *`, che blocca Redis finché non ha finito, usa la ricerca nella scheda Chiavi: usa `SCAN` e non blocca nulla.

## Server

- **Panoramica**: versione, uptime, memoria usata e massima, frammentazione, client, operazioni al secondo, hit rate, chiavi espulse, ultimo salvataggio, ruolo, più tutti i parametri di `INFO` filtrabili.
- **Grafici**: operazioni/s, memoria, client, hit rate, traffico di rete, aggiornati ogni 1–10 secondi (solo con la scheda aperta).
- **Slowlog**: le ultime 100 operazioni lente.
- **Client connessi**.

## Monitor

**Avvia MONITOR** mostra in tempo reale tutti i comandi ricevuti da Redis, con filtro e pausa.

> [!WARNING]
> MONITOR può ridurre le prestazioni di Redis fino al 50%. Usalo per poco tempo: si ferma comunque da solo dopo 10 minuti. Con troppo traffico alcune righe vengono scartate (viene indicato quante).
