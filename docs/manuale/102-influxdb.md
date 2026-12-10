# InfluxDB

Una risorsa **InfluxDB** è un database InfluxDB 2.x (per esempio quello dove Node-RED scrive le serie temporali: `oeeDataPoint`, `piecesDeclaration`…) raggiunto dal server, come gli altri database: con il tunnel SSH si indica come lo vede il server, di solito `127.0.0.1:8086`. Serve a **guardare i dati**, in tabella e in grafico, senza aprire la porta 8086 né la pagina di Influx in Chrome. È **in sola lettura**: Skipper non scrive e non cancella nulla.

![InfluxDB: measurement a sinistra, costruttore della query, Flux e grafico](img/influxdb.jpg)

## Aggiungere InfluxDB

Dalla Panoramica del server, **Aggiungi risorsa** e tipo **InfluxDB 2.x (serie temporali)**:

- **Host** e **Porta**: come li vede il server, di solito `127.0.0.1` e `8086`.
- **Organizzazione**: il nome dell'organizzazione InfluxDB (nel `.env` dell'app è `INFLUX_ORG`). Vuota va bene se il token ne vede una sola: Skipper la trova da sé.
- **Token API**: resta nel portachiavi del Mac, come le password.
- **HTTPS**, se Influx risponde in https; **Accetta qualunque certificato** per un certificato autofirmato (cifra ma non verifica chi risponde). Attraverso il tunnel il certificato si controlla sul nome vero del server Influx. Se l'host è un indirizzo IP, attraverso il tunnel il certificato non si può controllare e non viene verificato: la connessione resta protetta dal canale SSH.

**Compila dal .env** (o **Rileva dal .env** nella Panoramica) legge `INFLUX_URL`, `INFLUX_API_TOKEN` e `INFLUX_ORG` dell'app Laravel. **Prova** controlla che Influx risponda e che token e organizzazione siano giusti. È supportata solo la versione 2.x: con una 1.x la prova lo dice.

> [!TIP]
> Il token del `.env` dell'app di solito può anche scrivere. Skipper blocca comunque le scritture, ma per stare tranquilli conviene un **token di sola lettura**: nella pagina di Influx, **Load Data → API Tokens → Generate API Token → Custom API Token**, spunta **Read** sui bucket che servono e nient'altro. Da terminale sul server: `influx auth create --org <organizzazione> --read-buckets --description skipper`.

## Bucket e measurement

A sinistra scegli il **bucket** (quelli di sistema, `_monitoring` e `_tasks`, sono in fondo) e sotto compare l'elenco delle **measurement**, con la ricerca. L'elenco mostra le measurement con dati negli ultimi 30 giorni: col menu accanto alla ricerca cerchi in 1 o 7 giorni (più veloce) o in un anno (per i dati vecchi). Lo stesso periodo vale per campi, tag e valori dei filtri.

## Costruire la query

Scelta una measurement, in alto:

- **Campi**: clic per sceglierne uno o più; nessuno scelto = tutti.
- **Filtri**: un pulsante per ogni tag (es. `sezione`, `tipologia`, `macchina`). Si apre l'elenco dei valori presenti, con la ricerca: spunta quelli che ti servono. I valori tengono conto degli altri filtri: con `sezione = presse` il filtro `macchina` propone solo le macchine delle presse. **tutti** toglie il filtro.
- **Intervallo**: dagli ultimi 15 minuti agli ultimi 90 giorni, oppure **Personalizzato…** con data e ora di inizio e fine (fine vuota = adesso), nell'ora del Mac.
- **Aggregazione**: **automatica** (circa 600 punti per serie, qualunque sia l'intervallo), una finestra fissa (10 secondi … 1 giorno) oppure **nessuna** per i dati grezzi; con la funzione **media**, **massimo**, **minimo**, **ultimo**, **somma**, **conteggio** o **mediana**. Media, somma e mediana lasciano fuori i campi testuali (non si possono sommare).

**Esegui** (⌘↵) lancia la query; **Annulla** la ferma mentre gira. **Aggiorna** la rilancia da sola ogni 10 secondi, 30 secondi o minuto, comodo per seguire una macchina in diretta.

## Flux

Sotto il costruttore c'è la query **Flux** che ne risulta: si può copiare o modificare a mano, per esempio per un `group()`, un `pivot()` o un calcolo con `map()`. Appena la modifichi compare **modificata a mano** e il costruttore non la tocca più; **Ripristina dal costruttore** torna alla query generata (le modifiche a mano si perdono). Il riquadro si allunga e si accorcia trascinando il bordo in basso.

Le query che **scrivono o chiamano servizi esterni** vengono rifiutate prima di partire: la funzione `to()` e gli `import` di pacchetti come `http`, `sql`, `mqtt`, `slack` o `experimental`. Sono ammessi i pacchetti di sola lettura e calcolo (`influxdata/influxdb/schema`, `strings`, `math`, `date`, `timezone`, `regexp`, `array`, `join`, `types`, `interpolate`, `experimental/aggregate`).

Il bucket, la measurement, il costruttore e la query restano salvati per ogni risorsa e si ritrovano alla prossima apertura.

## Grafico e tabella

**Grafico** disegna una linea per serie (una per combinazione di tag) e un riquadro per **campo**, così valori di scala diversa non finiscono sullo stesso asse. Accanto al titolo ci sono i tag uguali per tutte le linee, nella legenda quelli che le distinguono; clic su una voce della legenda per nasconderla o mostrarla (al massimo 8 linee insieme per riquadro). Passando col mouse vedi i valori di tutte le linee in quell'istante, in tutti i riquadri. **Trascina** sul grafico per ingrandire un intervallo: diventa l'intervallo personalizzato e la query riparte (con la query modificata a mano lo zoom non c'è). I campi testuali non si disegnano: sono elencati sotto, e si vedono nella tabella.

**Tabella** mostra le righe come le restituisce Influx, senza le colonne tecniche (`result`, `table`, `_start`, `_stop`) e con gli orari nell'ora del Mac. **Campi in colonne** mette una riga per istante e combinazione di tag e una colonna per campo, più facile da leggere con più campi. **Copia** copia le righe selezionate (o tutte) in TSV, CSV, JSON o come INSERT.

Il pulsante **schermo intero** in alto a destra dei risultati (o <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>F</kbd>) porta grafico o tabella su tutta la finestra: i riquadri del grafico si dividono l'altezza, e in alto restano la measurement, l'intervallo ed **Esegui**, con l'aggiornamento automatico che continua. <kbd>Esc</kbd> o lo stesso pulsante tornano indietro.

Una query restituisce al massimo **50.000 righe**: oltre, il risultato viene troncato (lo dice un avviso) e Influx smette di lavorare. Restringi l'intervallo, aggiungi filtri o usa un'aggregazione.
