# Database e tabelle

Questo capitolo vale per MySQL/MariaDB, PostgreSQL e SQLite. Per Redis vedi [Redis](10-redis.md).

![Una tabella aperta con i filtri attivi](img/tabella.jpg)

## Barra degli strumenti

In cima all'area di lavoro:

- **DB** (su PostgreSQL **Schema**): il database o lo schema su cui lavori. Puoi cambiarlo in qualsiasi momento; elenco delle tabelle, ricerca e dump seguono la scelta.
- Su PostgreSQL, prima di **Schema**, la tendina **DB** elenca i database del server a cui l'utente può collegarsi. Scegliendone un altro la risorsa si ricollega a quel database: si chiudono le schede di tabelle e strutture del database precedente, le query restano aperte e girano sul nuovo. La scelta vale per tutto (query, dump, Claude Code) fino alla chiusura di Skipper, poi si torna al database indicato nella risorsa, che non viene modificata.
- **Cerca**: cerca un valore nei dati o un nome nella struttura, vedi [Cerca](06-cerca.md).
- **Code e job falliti**: compare se il database ha le tabelle `jobs` o `failed_jobs`, vedi [Server, code e replica](09-server-e-code.md). Si apre anche dalla sezione [Laravel](09-server-e-code.md#laravel) del server.
- **Utenti**: utenti e permessi, vedi [Utenti e permessi](07-utenti.md). Non su SQLite.
- **Processi**: le query in esecuzione sul server. Non su SQLite.
- **Replica**: stato della replica, solo MySQL.
- **Host**: stato del server (dischi, memoria, servizi, log), solo con tunnel SSH.
- A destra **Dump** e **Ripristina**, vedi [Backup, esportazioni e importazioni](08-backup-e-trasferimenti.md). Su SQLite c'è **Salva copia**.

Ogni strumento si apre in una scheda; premendo di nuovo il pulsante torni alla scheda già aperta.

## Elenco degli oggetti

A sinistra ci sono tabelle, viste, procedure, funzioni e trigger del database selezionato, divisi in sezioni richiudibili (procedure, funzioni e trigger partono chiusi).

- **Filtra oggetti…** restringe l'elenco per nome; il pulsante accanto lo ricarica.
- Accanto alle tabelle c'è il numero stimato di righe; passando il mouse vedi commento e dimensione.
- **Clic su una tabella o vista**: la apre in una scheda. Se è già aperta torna a quella.
- **Clic su procedura, funzione o trigger**: ne mostra la definizione (sola lettura).
- La colonna si allarga **trascinando il bordo destro** (tra 180 e 640 pixel); il doppio clic sul bordo la riporta alla larghezza iniziale. La larghezza viene ricordata.

## Schede

- **+ Query** (in fondo alle schede) apre un nuovo editor SQL: «Query 1», «Query 2»…
- Si chiude una scheda con la **X** o con un clic del **tasto centrale** del mouse. Chiudere una scheda di query chiude anche la sua sessione sul database.

## Vista tabella

Ogni tabella aperta ha quattro sotto-schede: **Dati**, **Struttura** (vedi [Struttura delle tabelle](05-struttura.md)), **DDL** (l'istruzione CREATE, in sola lettura) e **Info** (vedi [Informazioni sulla tabella](#informazioni-sulla-tabella)). Accanto è mostrata la query SQL generata dai filtri e dall'ordinamento.

### Paginazione e conteggio

- Le righe si sfogliano a pagine con ◀ ▶; la dimensione della pagina è scelta tra 100, **200** (predefinita), 500 e 1000 righe.
- Le tabelle **piccole** vengono contate da sole: all'apertura e a ogni filtro compare «1–200 di N». La soglia è **50 MB** (dati + indici, come nell'elenco delle tabelle) e si cambia dalla freccia accanto a **Conta** o dalla scheda Info; 0 = mai. Sopra la soglia, senza filtri, vedi la stima («di ~N»).
- **Conta** calcola il totale delle righe con il filtro corrente (`COUNT(*)`) quando vuoi: su tabelle grandi può essere lento. Se il conteggio automatico è attivo per la tabella, il pulsante mostra «auto».
- **Ricarica** rilegge la pagina.

### Informazioni sulla tabella

La scheda **Info** raccoglie in un colpo d'occhio quello che serve sapere su una tabella. Ogni riquadro è facoltativo: se mancano i permessi per leggere un dato (per esempio `performance_schema` su MySQL) il riquadro manca e in fondo una nota spiega perché.

- **Riepilogo**: righe (esatte se contate, altrimenti la stima con il link «conta»), peso totale con la barra dati / indici / spazio libero, dimensione media di una riga, data di **creazione** e di **ultima modifica** (MySQL), ultimo aggiornamento delle statistiche, motore e collation, e la soglia del conteggio automatico.
- **Auto-increment**: valore attuale, massimo consentito dal tipo della colonna e percentuale usata. Sopra il 50% la barra diventa arancione, sopra l'80% rossa: è il momento di passare a un tipo più grande prima che gli inserimenti si blocchino.
- **Dati recenti**: ultimo id, ultimo `created_at` / `updated_at` (anche come numero Unix, come nella tabella `jobs` di Laravel) e un grafico delle **righe create al giorno** negli ultimi 30 giorni. Su tabelle grandi le colonne non indicizzate non vengono lette per non rallentare il server: c'è il link «calcola comunque».
- **Attività dal riavvio del server**: righe lette (e quante **senza indice**, cioè con scansione di tutta la tabella), inserimenti, modifiche e cancellazioni. Su PostgreSQL anche le scansioni complete e con indice, le righe morte e l'ultimo VACUUM.
- **Indici**: colonne, dimensione, cardinalità e quante volte sono stati usati. Gli indici mai usati dal riavvio sono segnati **mai usato**.
- **Suggerimenti e note**: spazio libero da recuperare con OPTIMIZE TABLE, troppe righe morte, auto-increment vicino al limite, indici forse inutili.

> [!NOTE]
> La data di **ultima modifica** di MySQL (InnoDB) si azzera al riavvio del server e i contatori di attività e di uso degli indici partono dal riavvio: la scheda mostra quando il server è stato avviato, per capire quanto sono significativi. PostgreSQL non registra la data di creazione delle tabelle.

### Ordinamento

Clic sull'intestazione di una colonna: crescente, poi decrescente, poi nessun ordinamento. Le colonne della chiave primaria hanno l'icona di una chiave; passando il mouse sull'intestazione vedi tipo, NULL, default e commento.

### Colonne

- **Colonne n/tot** permette di nascondere colonne (con ricerca, «tutte», «nessuna», «mostra tutte»).
- **Larghezza**: trascina il bordo destro dell'intestazione; doppio clic sul bordo per adattarla al contenuto. Con il tasto destro sull'intestazione: **Adatta tutte le colonne** e **Ripristina larghezze**. Le larghezze sono ricordate per ogni tabella.

## Filtri

Premi **Filtri** per aprire il pannello. Ogni condizione ha: colonna, operatore, valore e una casella per attivarla o disattivarla senza cancellarla. Le condizioni si uniscono in **AND** oppure **OR** (il pulsante cambia il modo per tutte).

| Operatore | Significato |
|---|---|
| `=`, `≠` | uguale, diverso (`≠` include anche i NULL) |
| contiene, non contiene, inizia con, finisce con | ricerca nel testo (su PostgreSQL ignora maiuscole/minuscole) |
| `<`, `≤`, `>`, `≥` | confronti |
| in lista | uno dei valori, separati da virgola o a capo |
| tra | intervallo tra due valori |
| è NULL, non è NULL | valore mancante o presente |
| vuoto | NULL oppure testo vuoto |

- **+ Condizione** aggiunge una riga.
- Il campo **SQL libero** accetta una condizione scritta a mano (es. `status = 'error' AND id > 100`), unita alle altre in AND.
- **Applica** (o <kbd>Invio</kbd> in un campo) esegue il filtro; **Rimuovi filtri** li toglie tutti.
- Filtri e colonne nascoste sono **ricordati per ogni tabella**.

> [!TIP]
> Il modo più rapido per filtrare è il **tasto destro su una cella**: «colonna = valore», «≠ valore», «contiene valore», «è NULL»… La condizione viene aggiunta e applicata subito. Lo stesso menu ha anche le azioni sulle righe, vedi [Menu del tasto destro](#menu-del-tasto-destro).

## Selezione e valore della cella

- Clic su una cella o sul numero di riga per selezionare; <kbd>⌘</kbd>+clic aggiunge o toglie righe, <kbd>⇧</kbd>+clic seleziona un intervallo.
- Frecce e <kbd>Tab</kbd> spostano la cella attiva.
- In basso il **pannello del valore** mostra il contenuto completo della cella attiva, con il JSON indentato e colorato, e il pulsante **copia** (copia il valore così com'è nel database). Se la colonna si può modificare, il pannello è anche un editor: vedi [Modificare valori lunghi e JSON](#modificare-valori-lunghi-e-json).

## Modificare i dati

La modifica dalla griglia è possibile solo sulle tabelle con **chiave primaria** (le viste e le tabelle senza chiave sono in sola lettura: per quelle usa l'editor SQL). Non si modificano colonne calcolate o binarie.

1. **Doppio clic** su una cella (oppure <kbd>Invio</kbd> o <kbd>F2</kbd>) per modificarla. <kbd>Invio</kbd> conferma, <kbd>Esc</kbd> annulla, il pulsante **NULL** imposta il valore NULL. I valori lunghi o JSON si modificano invece nel pannello in basso (vedi sotto).
2. **+ Riga** aggiunge una riga nuova: vengono inseriti solo i campi che compili, gli altri prendono il default del database.
3. **Elimina** segna le righe selezionate da eliminare (premendolo di nuovo le ripristini).
4. Le modifiche restano **in sospeso** e colorate: giallo modificata, verde nuova, rosso barrato da eliminare.
5. **Applica N modifiche** mostra le istruzioni SQL e chiede conferma; **Annulla** scarta tutto.

> [!WARNING]
> Ricaricare, cambiare pagina, ordinare o filtrare **scarta le modifiche non applicate** senza chiedere. Applica prima di spostarti.

In produzione la conferma è evidenziata in rosso («⚠️ PRODUZIONE — applicare N modifiche?»).

### Menu del tasto destro

Il tasto destro su una cella apre un menu con i filtri rapidi e le azioni sulle righe. Se la cella è in una riga **selezionata**, le azioni valgono per **tutte le righe selezionate**; altrimenti solo per quella riga.

- **Copia valore**: il valore della cella.
- **Copia N righe come**: TSV (Excel), CSV, JSON, tabella Markdown, SQL INSERT e, nelle tabelle con chiave primaria, **SQL UPDATE** (una UPDATE per riga con i valori delle colonne visibili, chiave esclusa) e **Condizione WHERE** sulla chiave (`id IN (…)`, da incollare in una query). Si usano le colonne visibili e i valori come li vedi, comprese le modifiche non ancora applicate; i nomi di tabella e colonne sono già tra virgolette nel formato del database.
- **Duplica N righe**: aggiunge righe nuove con gli stessi valori. Le chiavi autoincrementali, le colonne calcolate e quelle binarie restano vuote e le assegna il database; una chiave non automatica va cambiata prima di applicare.
- **Imposta colonna a NULL** e **Imposta colonna = valore**: mette NULL, o il valore della cella cliccata, nella stessa colonna di tutte le righe selezionate.
- **Elimina N righe** le segna da eliminare (le righe nuove spariscono subito); se sono già tutte segnate la voce diventa **Ripristina**.
- **Apri in una query**: apre una nuova scheda dell'editor SQL con `SELECT`, `UPDATE` o `DELETE` sulle righe scelte (per chiave primaria), da rivedere ed eseguire. L'UPDATE propone la colonna cliccata con il suo valore.
- **Copia N righe in**: nella tabella di un'altra connessione, vedi [Copiare tra connessioni](08-backup-e-trasferimenti.md#copiare-dati-tra-connessioni).

Duplica, Imposta ed Elimina sono **modifiche in sospeso** come quelle fatte a mano: non toccano il database finché non premi **Applica N modifiche**. Compaiono solo nelle tabelle modificabili (con chiave primaria); nelle viste restano filtri e copia.

### Modificare valori lunghi e JSON

Per testi lunghi e campi JSON la modifica nella cella è scomoda: si usa il **pannello del valore** in fondo alla tabella, un vero editor.

- Ci arrivi cliccando la cella e poi dentro il pannello, oppure con doppio clic, <kbd>Invio</kbd> o <kbd>F2</kbd> su un valore lungo (oltre 80 caratteri, su più righe o JSON): il cursore va direttamente nel pannello. I valori brevi restano modificabili nella cella.
- Il JSON è **indentato e colorato**, con le parti richiudibili; se non è valido compare l'avviso «JSON non valido» (non blocca: la colonna potrebbe essere un testo qualsiasi). I numeri restano esattamente come sono scritti (`10.50`, interi molto grandi).
- **Formatta** e **Compatta** cambiano solo l'impaginazione del JSON. Al salvataggio un JSON che nel database era **su una riga** torna su una riga, così l'indentazione serve solo a leggerlo; spunta **salva indentato** per salvarlo come lo vedi.
- **NULL** (se la colonna lo ammette) imposta il valore NULL.
- **Applica** (<kbd>⌘</kbd> <kbd>Invio</kbd>) aggiunge il valore alle **modifiche in sospeso**, come una modifica nella cella: la cella diventa gialla e salvi con **Applica N modifiche**. **Annulla** (<kbd>Esc</kbd>) torna al valore di partenza.
- Se cambi cella con una modifica non applicata, Skipper chiede se aggiungerla alle modifiche in sospeso: non la perdi per sbaglio.
- Il bordo superiore del pannello si **trascina** per cambiarne l'altezza (doppio clic: altezza normale); il pulsante ⤢ lo ingrandisce.

## Copiare ed esportare

- **Copia** (o **Copia selezione** se hai selezionato righe) mette negli appunti la pagina o la selezione, con le colonne visibili, in formato **TSV (Excel)**, **CSV**, **JSON**, **tabella Markdown**, **SQL INSERT** e, con la chiave primaria, **SQL UPDATE** o **Condizione WHERE** (vedi [Menu del tasto destro](#menu-del-tasto-destro)).
- **Esporta** salva su file **tutte** le righe che rispettano il filtro, non solo la pagina, vedi [Esportare](08-backup-e-trasferimenti.md#esportare-una-tabella-o-una-query).
- **Copia in…** copia le righe in una tabella di un'altra connessione, anche anonimizzandole, vedi [Copiare tra connessioni](08-backup-e-trasferimenti.md#copiare-dati-tra-connessioni).
- **Importa** carica righe da un file CSV, vedi [Importare un CSV](08-backup-e-trasferimenti.md#importare-un-csv).

## Processi

**Processi** mostra le query in esecuzione sul server in quel momento, con un pulsante per aggiornare. Vedi anche [Server, code e replica](09-server-e-code.md#processi).
