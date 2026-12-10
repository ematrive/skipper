# Backup, esportazioni e importazioni

Le operazioni lunghe (dump, ripristino, esportazione, copia, import, azioni Redis su molte chiavi) girano in background. Le segui nel **pannello attività** in basso a destra.

## Pannello attività

Per ogni operazione vedi stato, avanzamento (righe o byte, con barra se il totale è noto) e tempo trascorso.

- **Annulla** ferma l'operazione in corso.
- **Mostra** apre il file nel Finder quando l'operazione è finita.
- **avvisi** mostra eventuali avvertimenti (per esempio quelli di `mysqldump`).
- La **X** toglie dall'elenco le operazioni concluse.

Le operazioni concluse senza avvisi e senza un file da mostrare (per esempio i caricamenti sui server) si chiudono da sole dopo 5 secondi; tenendoci sopra il mouse restano aperte. Quelle fallite, con avvisi o con **Mostra** restano finché non le chiudi con la **X**.

### Messaggi

Nello stesso riquadro compaiono anche i messaggi di tutta l'app, sempre con la stessa forma: un'icona (✓ verde fatto, i azzurra informazione, ! gialla attenzione, ✕ rossa errore), il testo, selezionabile per copiarlo, e la **X**. Per esempio «Salvato …» nei Testi e nell'editor dei file, «Copiato», i risultati delle azioni su Docker e sui servizi, gli errori di un'azione sui file o nel terminale. Quelli verdi e azzurri si chiudono da soli dopo 5 secondi, gli avvisi gialli dopo 10 (col mouse sopra restano); gli errori restano finché non li chiudi. Lo stesso messaggio ripetuto, per esempio salvando più volte, non si accumula: sostituisce il precedente.

Restano invece al loro posto, dentro la schermata, gli errori che riguardano la schermata stessa (una cartella o un elenco che non si carica, un modulo da correggere) e gli avvisi che chiedono una scelta, come «modificato fuori da Skipper».

## Dump del database

**Dump** nella barra degli strumenti.

![La finestra del dump](img/dump.jpg)

- **Formato**:
  - **SQL compresso (.sql.gz)**, consigliato;
  - **SQL (.sql)**, non compresso: viaggia comunque compresso e viene decompresso mentre si salva;
  - **CSV, un file per tabella (.zip)** con separatore a scelta (il punto e virgola è quello che Excel in italiano apre direttamente);
  - **JSON, un file per tabella (.zip)**.
- **Tutto il database** oppure **Solo alcune tabelle** (con filtro e «tutte»/«nessuna»).
- **Contenuto** (solo SQL): Struttura e dati, Solo struttura, Solo dati. Su MySQL anche **procedure e funzioni**.
- **Container Docker**: di solito vuoto. Serve solo se `mysqldump`/`pg_dump` non sono installati sul server ma dentro un container. Gli strumenti si cercano nel PATH e, per PostgreSQL, anche nelle cartelle dei pacchetti (`/usr/lib/postgresql/N/bin`, `/usr/pgsql-N/bin`, la versione più recente); se mancano, l'errore dice quale strumento installare o di indicare il container.

Premi **Scegli file e avvia**: scegli dove salvare e il dump parte.

Come funziona:

- Il dump SQL viene creato **sul server** con `mysqldump` o `pg_dump` e scaricato compresso. Su MySQL usa `--single-transaction`: nessun blocco delle tabelle InnoDB, il sito continua a funzionare. Su PostgreSQL è uno snapshot coerente.
- La password del database non compare mai nei comandi eseguiti sul server.
- CSV e JSON contengono **solo i dati**: le righe vengono lette con una SELECT dalla connessione già aperta; struttura, viste e procedure non sono incluse.
- Su SQLite **Salva copia** crea una copia coerente del file, anche mentre è in uso.

## Ripristinare un dump

**Ripristina** nella barra degli strumenti:

1. **Scegli…** il file `.sql` o `.sql.gz` (la compressione viene riconosciuta da sola).
2. Scegli il **database di destinazione** (su PostgreSQL lo schema è quello scritto nel file).
3. Se il database gira in Docker e sul server manca il client (`mysql` o `psql`), indica il **Container Docker**, come per il dump.
4. Conferma.

> [!WARNING]
> Le tabelle presenti nel dump vengono **ricreate** (DROP TABLE + CREATE): i loro dati attuali vanno persi. Se un'istruzione fallisce il ripristino si ferma, ma quelle già eseguite restano applicate. In produzione devi riscrivere il nome della connessione.

## Esportare una tabella o una query

**Esporta** (nella vista tabella o nei risultati di una query) salva **tutte** le righe, non solo quelle visualizzate, leggendole a blocchi:

- **CSV (Excel, Numbers)** con separatore virgola, punto e virgola o tabulazione;
- **JSON**;
- **SQL INSERT**, con il nome della tabella modificabile.

Nella vista tabella l'esportazione rispetta filtro, ordinamento e colonne visibili.

## Copia rapida

Il modo più veloce per portare dati da una connessione all'altra, di solito la **stessa tabella** su un altro server (produzione → sviluppo, un cliente → un altro). Si avvia in tre modi:

- **Trascinando**:
  - una o più tabelle dall'elenco a sinistra (⌘-clic o Shift-clic per selezionarne più d'una);
  - oppure le righe selezionate nella griglia, prese dalla colonna dei numeri di riga.

  Rilasciale su una **connessione nella barra laterale**. Se tieni il puntatore fermo per un attimo sulla connessione, questa si apre e puoi rilasciare direttamente su una sua **tabella**, anche con un nome diverso. Le connessioni che non possono ricevere i dati (Redis, la connessione di partenza) appaiono sbiadite; Esc annulla il trascinamento.
- **Con il tasto destro**:
  - su una tabella: **Copia in ▸** con l'elenco delle connessioni (prima quelle aperte e quelle dello stesso cliente), oppure **Importa da altra connessione…**, che prende la tabella con lo stesso nome da un'altra connessione e la copia in questa;
  - su una cella della griglia: **Copia N righe in ▸** (le righe selezionate, o quella cliccata).
- **Dalla barra laterale**: tasto destro su una connessione → **Importa tabelle da altra connessione…**, poi spunti le tabelle da prendere.

Si apre una finestra compatta con sorgente e destinazione (schema compreso, modificabili), l'elenco delle tabelle e il loro stato (**esiste**, **verrà creata**, **manca**) e queste opzioni:

| Opzione | Effetto |
|---|---|
| Se la riga esiste già: **aggiornala** (predefinita) | le righe con la stessa chiave vengono sovrascritte con quelle della sorgente |
| … **lasciala com'è** | le righe già presenti restano invariate, si aggiungono solo le nuove |
| … **fermati con un errore** | come un INSERT normale: si ferma alla prima riga doppia |
| **crea le tabelle mancanti** | crea la tabella con la struttura della sorgente (solo fra database dello stesso tipo). Su MySQL la struttura è completa, chiavi esterne comprese, anche se la tabella collegata non c'è ancora; su PostgreSQL e SQLite vengono create colonne e chiave primaria, non indici e chiavi esterne |
| **svuota la destinazione prima** | solo per tabelle intere |
| **disattiva controlli chiavi esterne** | utile copiando più tabelle collegate (non su PostgreSQL) |

Le colonne vengono abbinate **per nome**: quelle che non esistono nella destinazione vengono ignorate e segnalate negli avvisi dell'attività. Se la tabella di destinazione **non ha chiave primaria**, le righe esistenti non si possono riconoscere: vengono aggiunte tutte (ripetendo la copia si creano doppioni) e l'attività lo segnala. Le tabelle vengono copiate una dopo l'altra in un'unica attività nel [pannello attività](#pannello-attivita). Su PostgreSQL, dopo la copia, i contatori delle colonne `serial`/identity vengono riallineati, così i nuovi inserimenti non collidono con gli id copiati.

Se la destinazione è di **produzione**, il pulsante è rosso e viene chiesta una conferma con il riepilogo; la conferma compare anche quando hai scelto di svuotare la destinazione. Per mappare colonne con nomi diversi, anonimizzare o filtrare con un WHERE usa **Opzioni avanzate…**, che apre la copia completa descritta qui sotto con la destinazione già scelta.

## Profili di copia

Una copia che ripeti spesso (per esempio «anagrafiche da PROD a staging, anonimizzate») si salva come **profilo** e si rilancia con un clic.

- **Salvare**: nella copia rapida o nella copia completa (**Copia in…** della tabella, o **Opzioni avanzate…**) imposta tutto e premi **Salva come profilo…**, poi dai un nome. Vengono salvate connessioni, schemi, tabelle e opzioni; nella copia completa anche mappatura delle colonne, anonimizzazione e filtro WHERE. Le **righe selezionate** non si salvano: un profilo copia sempre tabelle intere (o filtrate).
- **Usare**: **Profili di copia** nella barra laterale elenca i profili con sorgente → destinazione, tabelle, opzioni e l'esito dell'**ultima esecuzione**. **Esegui** apre le connessioni se serve, mostra il riepilogo e chiede conferma (in rosso se la destinazione è di produzione o se svuota le tabelle); la copia compare nel pannello attività. I profili si eseguono anche da <kbd>⌘</kbd> <kbd>K</kbd>, scrivendo «esegui» e il nome.
- **Modificare**: la matita riapre la finestra della copia già compilata; **Aggiorna «nome»** salva le modifiche sul profilo, **Salva come nuovo…** ne crea un altro. Ci sono anche **Duplica**, **Rinomina** ed **Elimina** (elimina solo il profilo, non i dati).

I profili restano su questo Mac (non sono condivisi con il team). Un profilo che usa una connessione eliminata resta in elenco, segnalato, finché non lo modifichi o lo elimini.

## Copiare dati tra connessioni

**Copia in…** nella vista tabella copia le righe in una tabella di **un'altra connessione** (per esempio da produzione a sviluppo), anche anonimizzandole.

1. Scegli **connessione**, **schema** e **tabella di destinazione** (deve già esistere).
2. Controlla la **mappatura delle colonne**: vengono abbinate per nome; «(non copiare)» esclude una colonna.
3. Per ogni colonna scegli l'**anonimizzazione**:

| Regola | Risultato |
|---|---|
| copia | il valore resta uguale |
| email finta | `user1a2b3c4d@example.invalid` |
| nome finto | nome e cognome italiani inventati |
| telefono finto | `+39 3…` con 9 cifre casuali |
| hash | 16 caratteri esadecimali |
| NULL | il valore viene tolto |
| valore fisso | il valore che scrivi |

4. Opzioni: **Filtro sorgente** (precompilato con il filtro attivo), **svuota la destinazione prima**, **disattiva controlli chiavi esterne** (non su PostgreSQL).
5. **Avvia copia** e conferma.

L'anonimizzazione è **deterministica**: lo stesso valore diventa sempre lo stesso valore finto, quindi i collegamenti tra tabelle anonimizzate restano coerenti. Le righe vengono inserite a blocchi, ognuno in una transazione: se un blocco fallisce, i precedenti restano copiati.

## Importare un CSV

**Importa** nella vista tabella carica un file CSV/TSV in una tabella **esistente**.

1. **Scegli…** il file. Il separatore viene riconosciuto da solo (o lo scegli tu); indica se la prima riga contiene le intestazioni.
2. Nell'anteprima delle prime 20 righe abbina ogni colonna del file a una colonna della tabella, oppure «(ignora)». L'abbinamento automatico ignora maiuscole, spazi, `_` e `-`.
3. Opzioni: **campi vuoti = NULL** e **svuota la tabella prima**.
4. Conferma. In produzione, se svuoti la tabella, devi riscriverne il nome.

Le righe vengono inserite a blocchi, ognuno in una transazione. Se annulli, le righe già inserite restano.
