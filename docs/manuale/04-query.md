# Editor SQL

Si apre con **+ Query** in fondo alle schede. Ogni scheda di query ha una **sessione dedicata** sul database: `SET`, `USE`, variabili e transazioni restano valide fino alla chiusura della scheda.

![L'editor SQL con il risultato di una query](img/query.jpg)

## Eseguire

- **Esegui** oppure <kbd>⌘</kbd> <kbd>Invio</kbd>. Se hai selezionato una parte del testo viene eseguita solo quella.
- Durante l'esecuzione il pulsante diventa **Interrompi**: annulla la query sul server.
- Accanto scegli lo **schema** (non su SQLite) e il **limite di righe** restituite: 100, **1.000** (predefinito), 10.000, 100.000.
- L'autocompletamento propone parole chiave SQL, tabelle e colonne del database corrente.

### Più istruzioni insieme

Puoi eseguire più istruzioni separate da `;`. Ognuna ha la sua scheda di risultato: «Risultato N (righe)» per le query che restituiscono righe, «Stmt N: X righe modificate» per le altre. Viene mostrato per primo l'ultimo risultato; a destra c'è il tempo di esecuzione. Gli errori sono in rosso.

### Conferme in produzione

Sulle connessioni di produzione, prima di eseguire `DROP`, `TRUNCATE`, `ALTER`, `RENAME`, `GRANT`, `REVOKE` e `DELETE`/`UPDATE` **senza WHERE** compare la conferma «PRODUZIONE — Eseguire un comando distruttivo?».

## Risultati

- «N righe», con «(troncato al limite)» se il risultato supera il limite scelto.
- Selezione, frecce, larghezza delle colonne e barra del valore funzionano come nella [vista tabella](03-dati.md#selezione-e-valore-della-cella). I risultati sono in sola lettura.
- **Copia** negli appunti (TSV, CSV, JSON, tabella Markdown, SQL INSERT) ed **Esporta** su file di tutte le righe della query, senza il limite.
- **Tasto destro** su una cella: **Copia valore** e **Copia N righe come**, negli stessi formati, per le righe selezionate (o solo per quella cliccata se non è selezionata).

### Grafico dei risultati

Quando il risultato ha almeno una colonna numerica compare, sopra la griglia, il selettore **Tabella / Grafico**. Il grafico è a **linee** se l'asse X è una data (o un numero) e a **barre orizzontali** se è un testo, per esempio il nome della coda. Skipper sceglie da solo l'asse X (la prima colonna con date, altrimenti la prima di testo) e i valori (le colonne numeriche, escluse quelle che si chiamano `id` o finiscono con `_id`). Puoi cambiarli nella riga sopra il grafico, fino a 4 serie insieme. Passa il puntatore sul grafico per leggere i valori esatti. Le barre mostrano le prime 60 righe: per scegliere quali, usa `ORDER BY` e `LIMIT` nella query.

Esempio: `SELECT DATE(created_at) AS giorno, COUNT(*) AS creati FROM jobs GROUP BY giorno ORDER BY giorno` disegna i job creati giorno per giorno.

## Piano di esecuzione (Spiega)

**Spiega** (MySQL, PostgreSQL e SQLite) mostra come il database eseguirebbe la query, o la sola istruzione selezionata, **senza eseguirla**. Il risultato compare nella scheda **Piano**, accanto ai risultati: un albero di passi (letture delle tabelle, join, ordinamenti, raggruppamenti) con le righe stimate, una barra che le confronta con il passo più grande e il costo.

Sono evidenziati in giallo i punti da guardare:

- **scansione completa** di una tabella grande, cioè nessun indice usato (con più di 1000 righe);
- indici possibili ma **nessuno usato**;
- **ordinamento senza indice** (filesort) e **tabelle temporanee**;
- in PostgreSQL, molte righe lette e poi **scartate dal filtro**, ordinamenti finiti **su disco** e stime molto diverse dalle righe reali.

Dalla freccia accanto a Spiega, **Spiega con ANALYZE** esegue davvero la query (solo le `SELECT`, su MySQL e PostgreSQL) e mostra righe e tempi reali; su produzione chiede conferma. «originale» mostra il piano così come lo restituisce il database.

## Assistente nelle query

Con il Claude Code del Mac (vedi [Assistente](104-assistente.md)):

- **✨ Chiedi** (o <kbd>⌘I</kbd> nell'editor) apre una riga sopra l'editor: descrivi cosa ti serve («ordini dell'ultima settimana con il nome del cliente») e premi Invio. La query viene **scritta** nell'editor, non eseguita: al posto della selezione se ne hai una (per modificarla: «aggiungi il totale per mese»), altrimenti in fondo. Claude riceve il tipo di database, lo schema con tabelle e colonne e la query attuale, **mai i dati delle tabelle**.
- **✨ Correggi**, accanto all'errore di una query: la versione corretta prende il posto di quella eseguita. <kbd>⌘Z</kbd> torna indietro.
- **✨ Perché è lenta?**, sopra il [piano di esecuzione](#piano-di-esecuzione-spiega): Claude legge la query, il piano e gli indici delle tabelle coinvolte e dice quali passi costano e quali indici aggiungere (con il `CREATE INDEX` da copiare).

## Salvare le query

**Salva** (o <kbd>⌘</kbd> <kbd>S</kbd>, che salva la selezione se c'è) chiede un **Nome** e dove renderla disponibile:

- **solo questa connessione**;
- **tutte le connessioni**: la query compare anche nella [Query multi-server](11-multi-cliente.md#query-multi-server).

## Cronologia e query salvate

Il pulsante **Cronologia** apre un pannello laterale con due schede:

- **Cronologia**: le query eseguite su questa connessione (le ultime 1000), con data, durata e righe o «errore».
- **Salvate**: le query salvate, con l'etichetta «tutte» per quelle condivise.

Clic su una voce per inserirla nell'editor, **doppio clic** per eseguirla subito. C'è una casella di ricerca; il cestino svuota la cronologia della connessione.

> [!NOTE]
> Prima di salvare una query in cronologia Skipper **oscura le password** scritte a mano: `IDENTIFIED BY '…'`, `PASSWORD '…'`, `SET PASSWORD … = '…'`, `SOURCE_PASSWORD = '…'`, `password=…` nelle stringhe di connessione. Diventano `'••••'`, anche nei messaggi d'errore. Le **query salvate** invece restano come le scrivi: non salvarci password. Per gestire le password degli utenti la via più comoda resta la scheda [Utenti](07-utenti.md).
