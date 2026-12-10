# Cerca

**Cerca** nella barra degli strumenti apre la ricerca sul database selezionato, con due modalità: **Dati** e **Struttura**.

## Cercare un valore nei dati

Scrivi il valore (un codice ordine, un'email, un ID…) e premi **Cerca**. Skipper controlla **tutte le tabelle**, una alla volta, nelle colonne di testo (e in quelle numeriche se cerchi un numero). I risultati arrivano man mano, fino a **20 righe per tabella**, con le celle trovate evidenziate.

- **valore esatto (usa gli indici)**: cerca l'uguaglianza invece di «contiene». È molto più veloce e leggero, perché sfrutta gli indici.
- **Interrompi** ferma la ricerca; i risultati trovati restano.
- **Clic su una riga** apre la tabella già filtrata su quel valore.

> [!WARNING]
> La ricerca «contiene» legge per intero ogni tabella. Su database grandi può pesare sul server: per questo **in produzione chiede conferma**. Se conosci il valore completo usa «valore esatto».

## Cercare nella struttura

Con **Struttura** il testo viene cercato:

- nei **nomi** di tabelle, viste, colonne, indici, chiavi esterne, procedure, funzioni e trigger;
- nei **tipi** delle colonne e nei dettagli (colonne di un indice, destinazione di una chiave esterna, evento di un trigger);
- nei **commenti** e nei valori di **default**;
- nelle **definizioni** di viste, procedure, funzioni e trigger.

![Ricerca nella struttura](img/cerca-struttura.jpg)

I risultati sono raggruppati per tipo, con l'indicazione di dove è stato trovato il testo («nel commento», «nella definizione»…) e un estratto. Un clic apre l'oggetto.

> [!TIP]
> Per sapere **dove viene usata una tabella o una colonna** cercane il nome in Struttura: trovi le chiavi esterne che la referenziano e le viste, procedure e trigger che la citano.

La ricerca nella struttura legge solo il catalogo del database: è immediata e non pesa sul server, anche in produzione. Se l'utente della connessione non può leggere una parte del catalogo (per esempio il codice delle procedure) viene segnalato e si cerca nel resto.
