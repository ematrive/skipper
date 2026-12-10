# Struttura delle tabelle

La sotto-scheda **Struttura** di una tabella mostra colonne, indici e chiavi esterne, e permette di modificarli. Sulle viste è in sola lettura.

![La struttura di una tabella: colonne e indici](img/struttura.jpg)

## Come funziona

Le modifiche non vengono applicate subito: si accumulano come «etichette» in cima (es. «+ colonna note», «~ colonna nome», «− indice ix_codice»), ognuna con una **X** per toglierla. Quando sei pronto premi **Anteprima e applica (N)**: vedi le istruzioni `ALTER` che verranno eseguite e confermi.

**Annulla modifiche** scarta tutto quello in sospeso.

## Colonne

- **+ Colonna** apre il dialogo «Nuova colonna».
- Passando il mouse su una colonna: **Modifica** ed **Elimina colonna** (**Ripristina** per ripensarci).

Nel dialogo della colonna:

- **Nome** e **Tipo** (con esempi per il tipo di database);
- **Valori NULL**: ammessi oppure non ammessi (`NOT NULL`);
- **Default**: nessuno, `NULL`, un valore (testo o numero) oppure un'espressione SQL (es. `CURRENT_TIMESTAMP`);
- **Auto incremento**;
- **Commento** (non su SQLite);
- **Posizione** (solo MySQL, colonne nuove): in fondo, all'inizio o dopo una colonna.

## Indici

- **+ Indice**: colonne separate da virgola, tipo normale o `UNIQUE`, nome (vuoto = automatico).
- Per eliminare un indice clicca sul suo nome (la chiave primaria è esclusa); un secondo clic annulla.

Le chiavi esterne sono mostrate in sola lettura.

## Applicare in sicurezza

- **MySQL**: ogni `ALTER` ha effetto subito e non si può annullare; su tabelle grandi può bloccare la tabella per tutta la durata. Meglio farlo fuori orario.
- **PostgreSQL**: tutte le modifiche vengono eseguite in **un'unica transazione**: o vanno tutte a buon fine o nessuna.
- **Produzione**: dopo l'anteprima devi riscrivere il nome della tabella per confermare.
