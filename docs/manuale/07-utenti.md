# Utenti e permessi

**Utenti** nella barra degli strumenti (MySQL/MariaDB e PostgreSQL) mostra gli account del server e, se l'utente della connessione ha i privilegi necessari, permette di gestirli. Su PostgreSQL si parla di **ruoli**.

![La gestione utenti con i permessi di un account](img/utenti.jpg)

## Prima di tutto

- In cima vedi con quale utente sei connesso («connesso come …») e la versione del server.
- Se compare l'avviso giallo **«potresti non avere i permessi per gestire gli utenti»**, l'utente della connessione sembra non avere i privilegi necessari. È solo una stima: i privilegi ottenuti tramite ruoli non sono visibili. I pulsanti restano attivi e decide il server; in caso di rifiuto vedi il suo messaggio.
- **Ogni modifica** mostra prima le istruzioni SQL che verranno eseguite e chiede conferma. Le password nell'anteprima sono sempre mascherate (`'••••'`) e **non finiscono mai nella cronologia**.
- L'utente con cui sei connesso è segnato «sei tu» e non può essere eliminato, bloccato o rinominato.

## Creare un utente

**Nuovo utente** (o **Nuovo ruolo**):

- **Utente** e, su MySQL, **Host** da cui può collegarsi: `%` (ovunque, predefinito), `localhost`, oppure un indirizzo o una rete come `10.0.%`.
- **Password** e **Ripeti password**. Il pulsante con i dadi genera una password casuale di 20 caratteri; c'è anche il pulsante per copiarla. Su MySQL la password è obbligatoria e si può scegliere il plugin di autenticazione.
- Su PostgreSQL: **LOGIN** (può connettersi), **CREATEDB**, **CREATEROLE** e il limite di connessioni.

Dopo la creazione selezionalo nell'elenco per assegnare i permessi.

> [!NOTE]
> Su PostgreSQL la password viene trasformata in un hash SCRAM-SHA-256 direttamente da Skipper: la password in chiaro non arriva mai al server né ai suoi log.

## Gestire un account

Selezionando un account compaiono:

- **Password**: imposta una nuova password (stesse opzioni della creazione).
- **Rinomina**: nuovo nome (e host su MySQL). Richiede di riscrivere il nome attuale.
- **Blocca** / **Sblocca**: l'account bloccato non può più collegarsi (su PostgreSQL toglie il LOGIN). Bloccare richiede di riscrivere il nome.
- **Elimina**: l'utente perde subito l'accesso. Bisogna riscrivere il nome dell'utente e, in produzione, anche quello della connessione.
  - Su PostgreSQL un ruolo che possiede tabelle o altri oggetti non si può eliminare direttamente: scegli **Riassegna gli oggetti posseduti a** un altro ruolo. Vale solo per il database connesso; se il ruolo possiede oggetti in altri database l'errore lo indica.

## Permessi

La scheda **Permessi** funziona per **ambito**:

- **MySQL**: Globale, Database oppure Tabella.
- **PostgreSQL**: Database, Schema oppure Tabelle (una tabella o «tutte le tabelle» dello schema).

Scelto l'ambito, le caselle mostrano i privilegi attuali. Spunta e togli quelli che ti servono: le aggiunte diventano verdi, le rimozioni rosse barrate. **Applica (+N −M)** esegue solo le differenze (`GRANT` e `REVOKE`).

- **tutti** / **nessuno** selezionano o tolgono tutto.
- **GRANT OPTION** permette all'utente di concedere a sua volta quei privilegi.
- Su PostgreSQL, con «tutte le tabelle», **anche le tabelle future** concede i privilegi anche sulle tabelle che verranno create (vale per quelle create dall'utente con cui sei connesso).
- Togliere privilegi chiede conferma; togliere privilegi globali richiede di riscrivere il nome dell'utente.

A lato vedi i **Permessi attuali** dell'account (clic su una voce per aprire quell'ambito), i ruoli di cui è membro e, su MySQL, il risultato di `SHOW GRANTS`.

> [!NOTE]
> Su MySQL, nei permessi a livello di database, `_` e `%` nel nome del database funzionano come caratteri jolly.

## Account (MySQL)

Mostra lo stato dell'account (plugin, blocco, scadenza della password) e il pulsante **Fai scadere la password**: al prossimo accesso l'utente dovrà cambiarla.

## Attributi e ruoli (PostgreSQL)

- **LOGIN**, **SUPERUSER**, **CREATEDB**, **CREATEROLE**, **REPLICATION**, limite di connessioni (`-1` = nessuno), scadenza («Valido fino a», vuoto = sempre). **Salva attributi** applica le modifiche. Dare SUPERUSER o togliere LOGIN richiede la conferma rinforzata.
- **Membro dei ruoli**: aggiungi il ruolo a un gruppo o toglilo con la **X**.
