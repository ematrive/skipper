# Introduzione

Skipper è un client desktop per i database e i server remoti: MySQL/MariaDB, PostgreSQL, SQLite e Redis. I server si raggiungono con un tunnel SSH, anche attraverso una VPN come NetBird, senza esporre i database su Internet.

Per installarlo sul Mac vedi [Installare Skipper](015-installazione.md).

Con Skipper puoi:

- sfogliare, filtrare e modificare i dati delle tabelle;
- scrivere ed eseguire query, salvarle e ritrovarle nella cronologia;
- modificare la struttura delle tabelle, cercare valori o nomi in tutto il database;
- gestire utenti e permessi;
- fare dump, ripristini, esportazioni, importazioni e copie anonimizzate;
- controllare lo stato dei server (dischi, memoria, servizi, log) e delle code Laravel;
- esplorare e gestire Redis (chiavi, memoria, code, Pub/Sub, console);
- copiare tabelle o righe da una connessione all'altra trascinandole, e confrontare i dati di due connessioni;
- controllare tutti i clienti insieme (dashboard, query e comandi su più server, confronto schemi e dati).

![La finestra di Skipper con una connessione MySQL aperta](img/interfaccia.jpg)

## La finestra

- **Barra laterale (a sinistra)**: in alto la freccia **Indietro**, la ricerca e il pulsante **+** per un nuovo server, poi **Home**, **Questo Mac**, **Dashboard**, [**Password**](0936-password.md), [**Note**](0937-note.md) e [**Notizie**](09375-notizie.md) e gli altri strumenti per tutti i clienti raccolti in tre cartelle: **Più server** (Query multi-server, Comandi su più server), **Confronti e copie** (Confronto schemi, Confronto dati, Profili di copia) e **Produzione** ([Procedure](0925-procedure.md), Registro produzione). Un clic sul nome della cartella la apre o la chiude e la scelta viene ricordata; anche a cartella chiusa lo strumento aperto resta visibile sotto il nome. Strumenti e cartelle si **riordinano trascinandoli**, comprese le **Pagine web**: una linea azzurra mostra dove finiranno, e lo spostamento avviene quando rilasci (<kbd>Esc</kbd> annulla). Uno strumento può anche uscire da una cartella o entrarci. Per portarlo in cima (per esempio **Procedure**) lascialo sopra o sotto una delle voci in cima. Per metterlo in una cartella lascialo tra le sue voci, oppure sul nome della cartella (riquadro azzurro), che lo mette in fondo. Se la cartella è chiusa e tieni lo strumento fermo sul nome, si apre e puoi scegliere il punto. Una cartella rimasta vuota resta al suo posto, pronta a ricevere altri strumenti. L'ordine resta salvato. Vedi anche [Personalizzare il menu di sinistra](#personalizzare-il-menu-di-sinistra). Poi i **server raggruppati per workspace** (es. SinLog, Portale), ognuno con le sue risorse (database, Redis, broker MQTT, InfluxDB, S3). In fondo c'è **Guida**, che apre questo manuale. Vedi [Server e risorse](02-connessioni.md).
- **Intestazione del server**: workspace e nome, badge **PRODUZIONE** se è un server di produzione, utente e host SSH, i [Fissati](#fissati), pulsanti **Affianca**, **Note** (se il server ha delle note) e **Server** per modificarlo.
- **Barra del server**: **Panoramica** (le risorse da avviare), le risorse avviate e gli strumenti: per i server SSH **File**, **Terminale**, **Host**, **Laravel** (se c'è un'app Laravel), **Log** e **Docker** (se c'è), poi **Timeline**, **API** e **Tunnel**. Gli strumenti si **riordinano trascinandoli** e l'ordine vale per tutti i server e per [Questo Mac](093-questo-mac.md); tasto destro → **Ripristina l'ordine predefinito** per tornare a quello di partenza.
- **Intestazione della risorsa**: nome, host e database, versione, **Note**, **Modifica** e **Connetti**/**Disconnetti**; sotto, la **barra degli strumenti** con il database selezionato a sinistra e gli strumenti disponibili. Le risorse SQL e Redis hanno la stessa impostazione.
- **Area di lavoro**: elenco delle tabelle (o delle chiavi Redis) a sinistra, schede aperte a destra.
- **Barra di stato (in fondo)**: latenza della connessione, misurata ogni minuto mentre è visibile (pallino verde, giallo oltre i 300 ms, rosso se non risponde), il percorso (via SSH o diretto) e da quanto è connessa.

### Indietro

La freccia **←** in alto a sinistra (anche con la barra compatta) riporta alla schermata precedente, e premuta ancora a quelle prima, qualunque strada tu abbia fatto: Home, Dashboard e gli altri strumenti, un altro server, una sua risorsa, File, Terminale, Host, API. Se clicchi per sbaglio qualcosa che ti porta altrove, un clic e sei di nuovo dov'eri, con le schede, le cartelle e i terminali come li avevi lasciati. Anche il tasto «indietro» del mouse fa lo stesso.

Ricorda le schermate, non quello che fai al loro interno: per le schede di un database ci sono <kbd>⌘</kbd> <kbd>[</kbd> / <kbd>⌘</kbd> <kbd>]</kbd> e lo swipe, per le cartelle di File la sua freccia. Le schede di modifica di un server o di una risorsa non vengono ricordate: Indietro da lì torna alla schermata di prima, senza salvare. Le schermate di server o risorse eliminati vengono saltate. La cronologia vale finché Skipper resta aperto e la freccia è spenta quando non c'è niente a cui tornare.

I server di produzione hanno una **striscia rossa** in cima e il badge PRODUZIONE nell'intestazione: è un promemoria costante che stai lavorando su dati reali.

## Home

All'avvio Skipper mostra la **Home** (la ritrovi in cima alla barra laterale, con <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>H</kbd> o dalla palette):

- un campo **Cerca** su server e risorse (nome, workspace, tag): ↑ ↓ per scegliere, **Invio** per aprire;
- **In corso**: tutto quello che hai aperto ora, come vedi in [Le cose aperte](#le-cose-aperte);
- **Claude Code**: le sessioni di Claude Code aperte su questo Mac, in qualsiasi terminale o editor, con progetto, branch, cosa stanno facendo e da quanto. In cima quelle che **aspettano un permesso** (in giallo), poi quelle che hanno finito e aspettano te. Un clic porta alla linguetta del Terminale di Skipper dove gira la sessione o, se gira altrove (iTerm, VS Code), apre un terminale nella sua cartella. Compare con il plugin di [Accesso da Claude Code](103-agenti.md#sessioni-di-claude-code) installato;
- **Richieste di assistenza**: le mail a helpdesk riconosciute da Claude, in attesa, prese o risolte, con **La prendo io** e **Indagine**, e **Tutte…** per la pagina [Assistenza](103-agenti.md#la-pagina-assistenza): [Richieste da helpdesk](103-agenti.md#richieste-da-helpdesk);
- **Oggi**: con l'account Google collegato, i prossimi impegni della giornata (calendari scelti in [Impostazioni → Google](14-impostazioni.md#google)), con **Partecipa** per Google Meet e un pulsante per ogni server nominato nel titolo (tra parentesi quadre o per nome); il titolo apre l'evento in Google Calendar;
- **Notizie**: se segui delle [Notizie](09375-notizie.md), le prime cinque da leggere (le più rilevanti prima, se Claude le ha valutate), quante sono arrivate da quando hai aperto la pagina e lo **Specchietto di oggi**; un clic apre la notizia nel lettore;
- le **risorse monitorate** con un problema o un avviso, con il motivo, e il collegamento alla Dashboard; se sono tutte a posto lo dice;
- **Recenti**: in cima la risorsa che avevi davanti all'ultima chiusura (**riprendi**), poi gli ultimi server e risorse aperti;
- **Preferite**: le risorse predefinite dei server (la stella) e le tabelle preferite.

All'avvio Skipper riapre le pagine com'erano alla chiusura; in alternativa si parte dalla Home o da una **disposizione scelta** (per esempio la Dashboard a sinistra e Note e Password a destra): [Impostazioni → Avvio](14-impostazioni.md#avvio-e-comportamento).

![La Home: ricerca, cose in corso, risorse monitorate, recenti e preferite](img/home.jpg)

## Più connessioni aperte

Puoi tenere aperte più risorse, anche di server diversi, e passare dall'una all'altra con un clic nella barra laterale o nella barra del server. Ognuna mantiene il proprio stato: database selezionato, schede, query scritte, filtri, chiave Redis aperta. Gli aggiornamenti automatici (grafici, stato del server, replica) si mettono in pausa quando la connessione non è visibile e ripartono quando ci torni.

Premendo **Disconnetti** lo stato di quella connessione si azzera.

## Le cose aperte

Quando hai aperte tante cose insieme (risorse di server diversi, terminali, query, file), la sezione **In corso** in cima alla Home le raccoglie tutte. C'è una card per ogni server, una per **Questo Mac** e una per le **Pagine web**, con in alto quella usata per ultima. Le card dei server di produzione hanno il bordo rosso e il badge PROD.

In ogni card ci sono le risorse e gli strumenti aperti (un database, Redis, File, Terminale, Host…) e, sotto, le loro schede: le schede SQL, i terminali, i testi, il file aperto nell'editor. Una risorsa compare quando è connessa o ha delle schede aperte, il Terminale e i Testi quando hanno almeno una scheda. Un clic su una voce ti porta lì, dentro la scheda giusta, anche se è nella parte destra della vista affiancata; un clic sul nome della card riporta a quello che avevi davanti su quel server.

Un pallino accanto alla voce dice cosa sta succedendo:

| Pallino | Significato |
|---|---|
| Verde che pulsa | Qualcosa è in corso: un comando nel terminale, una query |
| Blu | Ha finito ma non l'hai ancora guardato (terminale), o ci sono messaggi da leggere (pagina web) |
| Arancione | Modifiche non salvate (Testi, editor dei File) |
| Verde | Risorsa connessa |

La **✕** che compare passando sopra una risorsa la disconnette e la toglie dalla barra del server; su una pagina web chiude la pagina. Le schede (query, terminali, testi) si chiudono solo dal loro posto, per non perdere per sbaglio una modifica non salvata.

Le stesse voci sono anche nella palette dei comandi (<kbd>⌘</kbd> <kbd>K</kbd>), nella sezione **Aperte** in cima: con il campo vuoto le ultime usate, scrivendo qualche lettera si cerca tra tutte per nome, server o strumento.

Per passare da una all'altra senza mouse c'è <kbd>⌃</kbd> <kbd>Tab</kbd>, come <kbd>⌘</kbd> <kbd>Tab</kbd> tra le app del Mac: tenendo premuto <kbd>⌃</kbd> compare l'elenco delle cose aperte, dall'ultima usata; ogni <kbd>Tab</kbd> scende di una voce (<kbd>⇧</kbd> <kbd>Tab</kbd> risale) e rilasciando <kbd>⌃</kbd> ci vai. Un <kbd>⌃</kbd> <kbd>Tab</kbd> veloce riporta alla cosa che avevi davanti prima, e ripetendolo si fa avanti e indietro tra le due. <kbd>Esc</kbd> chiude l'elenco senza spostarti. Funziona anche dal terminale, dagli editor (il tasto non arriva al programma) e dentro una pagina web.

## Riprendere da dove avevi lasciato

Alla riapertura Skipper riconnette le risorse che erano aperte, in background, e mostra la pagina che avevi a sinistra con le schede di destra (se in Impostazioni hai scelto «All'avvio mostra: Home», la Home con **riprendi** sulla risorsa che avevi davanti). Per ognuna riapre lo schema e le schede: tabelle, oggetti, query con il testo che avevi scritto, ricerca, code, utenti, processi. Non riapre terminali e confronti dati. Se una connessione non si riapre, per esempio perché il server non risponde, un avviso in basso la elenca: aprila per vedere l'errore.

Per disattivarlo (o riattivarlo): [Impostazioni](14-impostazioni.md#avvio-e-comportamento) → «Riapri la sessione precedente», oppure ⌘K → «Non riaprire la sessione all'avvio».

## Fissati

Accanto ad **Affianca**, nell'intestazione in alto (di un server, di Questo Mac, di una pagina web o di uno strumento), puoi tenere fino a **5 fissati**: scorciatoie alle cose che usi tutti i giorni, come i siti fissati del browser. Un fissato può essere:

- una **risorsa** (un database, un Redis, un desktop remoto…);
- uno **strumento di un server**: «Initech · Terminale», «Delta · File», Host, Log, Docker, Tunnel, Timeline, API o Panoramica. Il fissato porta sempre a quel server, qualunque cosa tu abbia davanti; il pallino in basso ha il colore del server;
- **Questo Mac**, una **pagina web** o uno strumento per tutti i clienti (Procedure, Dashboard, Password…).

- **Aggiungere**: la puntina dopo i fissati apre l'elenco di **Affianca** (scrivi qualche lettera per trovare quello che serve, ↑↓ e Invio). In cima all'elenco c'è **Questa pagina**, cioè quello che hai davanti (una risorsa, «Initech · Terminale», una pagina web…): per fissarla basta la puntina e poi Invio, oppure tasto destro sulla puntina → **Fissa questa pagina**. Oppure tasto destro nella barra laterale: **Fissa in alto** su una risorsa, su Questo Mac o su uno strumento; su un server, **Fissa in alto** ha le voci dei suoi strumenti. Arrivati a 5 la puntina sparisce: per aggiungerne un altro, prima togline uno.
- **Aprire**: un clic apre il fissato al posto di quello che hai davanti (con la vista affiancata, sul lato attivo). <kbd>⌘</kbd>-clic lo apre affiancato a destra. Il fissato di quello che hai davanti è evidenziato.
- **Riordinare**: trascina un fissato a destra o a sinistra degli altri.
- **Togliere**: tasto destro sul fissato → **Togli dai fissati**, oppure dal tasto destro nella barra laterale.

I fissati sono gli stessi in ogni intestazione e restano salvati. Le Impostazioni non hanno **Affianca** e quindi nemmeno i fissati. Se elimini la risorsa, il server o la pagina a cui portano, il fissato sparisce da solo. Con la vista affiancata i fissati sono solo sul lato sinistro.

## Vista affiancata

Per lavorare su due risorse insieme (per esempio produzione e sviluppo dello stesso cliente, o due database dello stesso server) premi **Affianca** nell'intestazione del server e scegli la seconda (scrivi qualche lettera del nome, del server o del workspace per trovarla, ↑↓ e Invio per aprirla): compare a destra con il suo server, ognuna con il suo elenco di tabelle e le sue schede. Si apre anche dal tasto destro nella barra laterale (**Apri affiancata**) o dalla palette dei comandi. Si può affiancare un po' di tutto:

- **un server, già sulla sezione che serve**: nell'elenco ogni server ha le voci **Terminale**, **File**, **Host**, **Docker** e **Panoramica** (scrivi per esempio «delta term»), così due terminali o due File di server diversi stanno uno accanto all'altro. Dal tasto destro su un server, **Apri affiancato** ha le stesse voci;
- **lo stesso server una seconda volta**: per esempio File a sinistra e Terminale a destra, o due terminali. Il lato destro è indipendente: le sue schede del terminale sono nuove (con tmux, sessioni sue) e non vengono ricordate al riavvio, che riprende quelle del lato sinistro;
- **uno strumento**: Home, Multitasking (se l'hai acceso), Procedure, Dashboard, Query e Comandi su più server, Registro produzione, Confronti, Profili di copia, Password, Note, Notizie e Guida (gruppo **Strumenti** dell'elenco, tasto destro sullo strumento nella barra laterale → **Apri affiancato**, o ⌘K → **Affianca Procedure**…). Anche uno strumento a sinistra ha **Affianca** nella sua barra sottile in alto. Ogni strumento sta su un lato solo;
- **Questo Mac** e le **pagine web**: vedi [Affiancare il Mac a un server](093-questo-mac.md#affiancare-il-mac-a-un-server).

In cima all'elenco di **Affianca** scegli le **dimensioni** di partenza dei due lati: **1/3 · 2/3**, **½ · ½** o **2/3 · 1/3** (il primo numero è il lato di sinistra, quello già aperto). Si cambiano con un clic o con <kbd>Tab</kbd> mentre scrivi; se i due lati sono già affiancati, si adattano subito alla dimensione scelta. Ogni lato resta largo almeno circa 420 px: in una finestra stretta la divisione si avvicina alla dimensione scelta senza raggiungerla, e la scelta resta comunque evidenziata finché non sposti la barra. La scelta resta salvata e vale anche quando affianchi dal tasto destro o dalla palette; poi la barra centrale si può sempre trascinare.

Puoi affiancare anche **la stessa risorsa** (prima voce dell'elenco di **Affianca**), per tenere sott'occhio due tabelle dello stesso database: il pannello di destra ha schede e schema suoi.

- La **barra centrale** si trascina per dare più spazio a uno dei due pannelli (fra il 20% e l'80%); doppio clic per tornare a metà e metà. La posizione resta salvata.
- **Lato attivo**: il lato su cui hai cliccato per ultimo ha una sottile linea blu in alto. La barra laterale, la palette dei comandi e i link («Mostra nei File», «Apri terminale qui»…) aprono lì: con il lato destro attivo, un clic su un server nella barra laterale lo apre a destra e la sinistra resta com'è. Un server scelto nella barra laterale (o dall'icona di monitoraggio nella barra dei menu) si apre sempre sul lato attivo, sull'ultima pagina che avevi aperto (un altro clic porta alla panoramica), anche se è già aperto dall'altra parte. L'altro lato continua a mostrare lo stesso server sulla stessa pagina, ma come seconda copia: se era il primo pannello di quel server, cartella, terminali ed editor aperti lì ripartono da capo. Una risorsa (database, Redis…) già aperta su uno dei due lati invece rende attivo quel lato, senza scambi. La barra laterale evidenzia quello che c'è sul lato attivo.
- Puoi trascinare tabelle e righe da un pannello all'altro: rilasciale su una tabella dell'elenco o sulla tabella aperta dall'altra parte (vedi [Copia rapida](08-backup-e-trasferimenti.md#copia-rapida)).
- La **×** in alto a destra chiude la linguetta mostrata a destra (vedi sotto). Chiusa l'ultima, il lato destro sparisce. Le risorse restano aperte.

### Linguette del lato destro

Il lato destro può tenere aperte **più pagine**, una visibile alla volta, come le finestre di tmux. Le linguette sono nella barra sottile in fondo al lato destro. Il lato sinistro non cambia mai quando passi da una linguetta all'altra.

- **Aggiungere**: **Affianca** nell'intestazione, il **+** in fondo alle linguette, il tasto destro **Apri affiancata** e ⌘K **Affianca …** aprono la pagina in una **nuova linguetta**. Se quella pagina ha già una linguetta, si passa a quella.
- **Cambiare lato**: <kbd>⌘</kbd> <kbd>\</kbd> (sulla tastiera italiana `\` è il tasto a sinistra dell'1) passa dal lato sinistro al destro e viceversa: il lato diventa quello attivo (la riga blu in alto) e la tastiera va dove l'avevi lasciata, nel terminale o nell'editor. Funziona anche dentro una pagina web; da ⌘K è «Passa all'altro lato della vista affiancata».
- **Cambiare al volo**: un clic sulla linguetta, <kbd>⌘</kbd> <kbd>1</kbd>…<kbd>⌘</kbd> <kbd>8</kbd> per quella con quel numero e <kbd>⌘</kbd> <kbd>9</kbd> per l'ultima (anche mentre scrivi in un terminale o in una pagina web), oppure <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>←</kbd> / <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>→</kbd> (anche con il cursore dentro una pagina web). Le pagine restano vive in sottofondo: terminali, query e pagine web ripartono da dove erano, e la tastiera torna dove l'avevi lasciata (il terminale o l'editor della linguetta), senza bisogno di cliccarci dentro.
- **Navigare a destra**: con il lato destro attivo, un clic nella barra laterale o un link cambia la pagina della **linguetta corrente**, come prima. Se quello che apri ha già una sua linguetta, si passa a quella. Anche ⌃Tab e le **Aperte** portano alla linguetta giusta.
- Ogni linguetta mostra il colore del server e la sezione aperta («Initech · Terminale»; «Initech (2)» è la seconda copia dello stesso server). Se il server che sta a sinistra ha anche una linguetta, questa si apre come seconda copia. Questo Mac, una pagina web o uno strumento stanno su un lato solo: aprendoli a sinistra la loro linguetta sparisce dal lato destro (si passa alla linguetta successiva, o la vista affiancata si chiude se era l'ultima).
- **Rinominare**: doppio clic sulla linguetta (o tasto destro → **Rinomina…**), scrivi il nome e premi Invio; Esc annulla. Il nome resta anche quando la pagina cambia sezione e al riavvio; **Nome automatico**, nello stesso menu, torna al nome di Skipper. Passandoci sopra col mouse si vede anche il nome automatico.
- **Riordinare**: trascina una linguetta a destra o a sinistra delle altre. L'ordine resta anche al riavvio.
- **Chiudere**: la **×** sulla linguetta o il clic con il tasto centrale. Col tasto destro ci sono anche **Chiudi le altre** e **Chiudi tutte**. Chiudere una linguetta non disconnette niente.
- **Nascondere senza chiudere**: il pulsante a destra nella barra delle linguette (o tasto destro su una linguetta → **Nascondi la vista affiancata**, oppure <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>\</kbd>) toglie il lato destro e lascia tutta la finestra al lato sinistro, ma le linguette restano aperte e vive: terminali, query e pagine web continuano in sottofondo. Sul bordo destro resta una striscia sottile con il numero di linguette: un clic la riapre com'era. La riaprono anche <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>\</kbd>, <kbd>⌘</kbd> <kbd>1</kbd>…<kbd>⌘</kbd> <kbd>9</kbd> (direttamente sulla linguetta scelta), ⌘K → «Nascondi o mostra la vista affiancata» e qualsiasi **Affianca**. Se esci con il lato destro nascosto, al riavvio torna nascosto.
- Le linguette si riaprono al riavvio di Skipper secondo **All'avvio mostra** ([Impostazioni → Avvio](14-impostazioni.md#avvio-e-comportamento)): come alla chiusura, oppure quelle di una disposizione scelta.

## Più finestre

<kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>N</kbd> (menu **File → Nuova finestra**, anche dentro una pagina web, o ⌘K «Nuova finestra») apre un'altra finestra di Skipper, con tutta l'app: utile per tenere un server su un secondo monitor mentre lavori su un altro. Le finestre nuove si chiamano «Skipper (2)», «Skipper (3)»… e partono dalla Home.

- **In comune**: server, risorse e connessioni. Una connessione aperta in una finestra è aperta anche nelle altre, e **disconnetterla la chiude in tutte**. Anche le impostazioni valgono per tutte le finestre.
- **Sessione per finestra**: ogni finestra ricorda le sue pagine, le schede di destra, le query e i terminali. Con «All'avvio mostra: **Come alla chiusura**» ([Impostazioni → Avvio](14-impostazioni.md#avvio-e-comportamento)) alla riapertura di Skipper tornano anche le altre finestre aperte quando sei uscito, nello stesso posto e com'erano. Una finestra chiusa a mano non torna; con **Home** o una **disposizione scelta** torna solo la principale.
- **Solo nella finestra principale** (quella senza numero): la sincronizzazione del team, il controllo degli aggiornamenti e il tutorial delle novità.
- **Testi**: come le pagine web, stanno in una finestra alla volta e si spostano in quella da cui li apri. Prima di passare, la finestra che li aveva salva tutte le schede, anche le modifiche non salvate su file; lì compare «I Testi sono aperti in un'altra finestra» con **Mostrali qui** per riprenderli. I file aperti dal Finder vanno alla finestra che ha i Testi. Chiudendola, le schede restano salvate e si riaprono nella prossima finestra che apre i Testi.
- **Pagine web**: ogni pagina è una sola e si sposta nella finestra da cui la apri, come una scheda di Chrome trascinata in un'altra finestra: resta caricata, con il login e quello che stavi scrivendo. Nella finestra che l'aveva prima compare «aperta in un'altra finestra» con **Mostrala qui** per riprenderla. Chiudendo una finestra, le sue pagine tornano nella principale.
- **Terminali**: ogni finestra ha i suoi. Le sessioni tmux create in un'altra finestra hanno un suffisso proprio di quella finestra (`-w` e alcune lettere), così non si mescolano con quelle della principale e, quando la finestra torna all'avvio, i suoi terminali si riattaccano alle stesse sessioni.
- **Chiudere una finestra** chiude anche i suoi terminali e le sue query (una transazione aperta viene annullata); le connessioni restano aperte. Chiudendo la principale mentre ce ne sono altre, la principale si nasconde e torna con un clic sull'icona nel Dock; chiusa anche l'ultima delle altre, Skipper esce (a meno che sia attivo «tieni nella barra dei menu»).
- Avvisi e approvazioni (proposte degli agenti, procedure da approvare, promemoria delle note) compaiono in ogni finestra: quando rispondi in una (approvi, rimandi, segni fatto) spariscono anche dalle altre. Le notifiche del Mac arrivano una volta sola, e non mentre stai usando una qualsiasi finestra di Skipper.

## Il menu di Skipper

Nella barra dei menu del Mac, accanto al menu Apple, Skipper ha i suoi menu (le voci agiscono sulla finestra che hai davanti):

- **Skipper**: Informazioni, **Impostazioni…** (<kbd>⌘</kbd> <kbd>,</kbd>), **Cerca aggiornamenti…**, Nascondi, Esci.
- **File**: **Nuova finestra** (<kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>N</kbd>), **Nuovo server…**, **Nuova risorsa** sul server in primo piano, **Nuova pagina web…**, **Nuova nota**, **Nuovo testo**.
- **Modifica**: Annulla, Copia, Incolla, **Incolla e mantieni lo stile** (<kbd>⌥</kbd> <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>V</kbd>: incolla solo il testo, senza la formattazione; negli editor senza spostare il rientro), **Seleziona tutto** (<kbd>⌘</kbd> <kbd>A</kbd>: negli editor tutto il testo, anche la parte non visibile di un file lungo; nei File tutti gli elementi; nel terminale tutto lo storico)… e **Cerca e apri** (la palette, <kbd>⌘</kbd> <kbd>K</kbd>).
- **Vista**: barra laterale (<kbd>⌘</kbd> <kbd>B</kbd>), **Assistente** (<kbd>⌘</kbd> <kbd>J</kbd>), **Tema** (chiaro, scuro, come il Mac), **Zoom** dell'interfaccia (o della pagina web, se ci stai scrivendo dentro), Schermo intero.
- **Vai**: **Home** (<kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>H</kbd>), **Indietro**, **Dashboard**, **Questo Mac**, **Note**, **Password**, l'**altro lato** della vista affiancata (<kbd>⌘</kbd> <kbd>\</kbd>) e le linguette di destra (<kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>←</kbd> / <kbd>→</kbd>).
- **Finestra**: Contrai, Ridimensiona e l'elenco delle finestre di Skipper aperte.
- **Aiuto**: **Guida** (<kbd>F1</kbd>), **Novità**, **Tutorial delle novità**, **Esporta i log di diagnostica…**. In cima c'è la ricerca di macOS: scrivi una parola e trova la voce di menu.

Alcune voci mostrano la scorciatoia solo tra parentesi (⌘K, ⌘B, ⌘J, ⌘[): funzionano come sempre, ma non sono legate al menu perché dentro una pagina web servono al sito (⌘B grassetto, ⌘K link). Lo zoom del menu non ha scorciatoia: ⌘+ ⌘− ⌘0 restano a File, all'editor e al Desktop remoto, ognuno col suo zoom.

## Palette dei comandi

<kbd>⌘</kbd> <kbd>K</kbd> apre una casella da cui raggiungi tutto scrivendo poche lettere, anche non consecutive (`faijob` trova `failed_jobs`):

- le **risorse** (le apre e, se serve, si connette) e i **server** (aprono la risorsa predefinita o l'ultima pagina aperta su quel server);
- le **tabelle** delle risorse aperte, con il cliente e lo schema accanto;
- le **query salvate**, che si aprono in una nuova scheda;
- i **profili di copia**, da eseguire («esegui» e il nome);
- le **azioni**: nuova query, File e Terminale del server, affianca, gli strumenti multi-cliente, la guida, nuovo server, aggiungi risorsa.

A casella vuota mostra prima le **tabelle preferite** e poi le **recenti**. Per aggiungere una tabella ai preferiti: tasto destro sulla tabella → **Aggiungi ai preferiti** (compare una ★ accanto al nome). Muoviti con <kbd>↑</kbd> <kbd>↓</kbd>, apri con <kbd>Invio</kbd>, chiudi con <kbd>Esc</kbd>.

## Tasto destro

Il tasto destro apre sempre un menu di Skipper: sulle voci della barra laterale, sulle linguette, sulle tabelle, sui file, nel terminale e negli altri punti che hanno azioni proprie. Nei **campi di testo** e negli **editor** (SQL, Testi, Note…) il menu ha **Taglia**, **Copia**, **Incolla** e **Seleziona tutto**; su un testo selezionato altrove c'è **Copia**. Dove non c'è niente da fare non compare nessun menu (non più il menu di sistema con Ricarica o Inserimento automatico). Fanno eccezione le [pagine web](0935-pagine-web.md), che tengono il menu del sito.

## Barra laterale e pannelli ridimensionabili

Se i nomi dei server o delle risorse sono lunghi e vengono tagliati, trascina il **bordo destro** della barra laterale per allargarla (fino a 560 px); la larghezza viene ricordata. Doppio clic sul bordo per tornare a quella iniziale. Passando il puntatore su un nome tagliato compare il nome completo.

Lo stesso vale per **tutti i pannelli**: colonne laterali (tabelle, chiavi Redis, canali, sottoscrizioni MQTT, cronologia delle query), l'altezza dell'editor SQL sopra i risultati, il dettaglio di un messaggio MQTT e la barra di pubblicazione. Il bordo si evidenzia in azzurro al passaggio del puntatore: trascinalo per cambiare la misura, che viene ricordata; doppio clic per tornare a quella iniziale.

## Personalizzare il menu di sinistra

Oltre a riordinare strumenti e cartelle trascinandoli, col tasto destro su uno strumento, su una cartella o sullo spazio vuoto sotto gli strumenti puoi:

- **Nuova cartella…**: crea una cartella tua, con un nome e un'icona, in fondo alle altre; poi trascinaci dentro gli strumenti che vuoi. Una cartella tua si **elimina** dal suo menu (gli strumenti che contiene tornano in alto).
- **Rinomina…**: cambia nome e icona di una cartella, anche di quelle di Skipper (Più server, Pagine web…). Lasciando il nome vuoto torna quello di partenza.
- **Nascondi dal menu** / **Nascondi la cartella**: lo strumento o la cartella spariscono dalla barra, anche da quella compatta. Restano raggiungibili con la [palette dei comandi](#palette-dei-comandi) (<kbd>⌘</kbd> <kbd>K</kbd>). Per rimetterli: tasto destro → **Mostra nascosti**, scegli quale o **Mostra tutti**.
- **Aggiungi una voce**: una scorciatoia tua, in fondo agli strumenti (o alla cartella su cui hai fatto clic col tasto destro), che poi si trascina come gli strumenti:
  - **Risorsa, sezione o pagina…**: tutto quello che può diventare un [Fissato](#fissati): una risorsa, una sezione di un server (per esempio «Initech · Log»), Questo Mac, una pagina web, una dashboard personale. Si fa anche dal tasto destro su una risorsa o su un server → **Aggiungi al menu di sinistra**;
  - **Query salvata…**: il clic apre la query nell'editor della sua risorsa, **senza eseguirla**. Per una query salvata senza risorsa scegli tu su quale aprirla;
  - **Comando rapido…**: scegli il server e uno dei suoi comandi rapidi del Terminale; il clic lo esegue nel Terminale del server come dal menu ⚡: chiede i parametri se ne ha, e sui server di **produzione** chiede conferma prima di eseguirlo;
  - **Link…**: un sito che si apre nel browser (per tenerlo dentro Skipper usa le [Pagine web](0935-pagine-web.md)).

  Col tasto destro su una voce: **Apri**, **Apri affiancata**, **Rinomina…** (nome e icona) e **Togli dal menu**. Se ciò che una voce apre viene eliminato (la risorsa, la query, il server), la voce resta barrata finché non la togli.
- **Ripristina il menu predefinito…**: torna all'ordine iniziale, con i nomi di partenza e tutto visibile; le cartelle e le voci tue vengono eliminate (Skipper chiede conferma).

Le scelte restano salvate, finiscono nel backup delle impostazioni e valgono per tutte le finestre.

### L'elenco dei server

Il pulsante con i cursori, a destra nel campo **Cerca…**, apre **Elenco dei server**:

- **Mostra**: tutti i server, oppure solo quelli di **produzione**, solo quelli **connessi**, solo quelli **con avvisi** del monitoraggio, o solo quelli con un **tag** (del server o di una sua risorsa). Il filtro resta attivo anche al riavvio: lo ricorda un riquadro azzurro in cima all'elenco, con la **×** per toglierlo. Il pulsante ha un pallino azzurro finché c'è un filtro. La ricerca vale dentro il filtro.
- **Ordina**: **Per nome** (i numeri in ordine: «web 2» prima di «web 10»), **Ultimi usati** (prima i server aperti di recente, anche tramite una loro risorsa) o **A mano**: trascini i server dentro il loro workspace, con la linea azzurra che mostra dove finiranno.
- **Righe compatte**: meno spazio tra server e risorse, per vederne di più.
- **Sulla riga**: cosa mostrare accanto ai nomi: il tipo di risorsa (MySQL, Redis…), il numero di risorse di un server chiuso, l'icona «condiviso con il team» e il lucchetto della sola lettura.
- **Workspace nascosti**: per rimettere un workspace nascosto o **mostrarli comunque**, attenuati e con l'icona dell'occhio barrato.

I **workspace si riordinano trascinandone il nome**; quelli nuovi si mettono dopo, in ordine alfabetico. **Ordine dei workspace per nome** torna a quello alfabetico. Col tasto destro sul nome di un workspace: **Nuovo server**, **Nascondi il workspace** (per esempio un cliente chiuso) e le stesse voci di Elenco dei server. Un workspace nascosto sparisce dall'elenco, ma la ricerca lo trova comunque; in fondo all'elenco «1 workspace nascosto · mostra» li rimette in vista.

## Barra laterale compatta

Con <kbd>⌘</kbd> <kbd>B</kbd> (o il pulsante in alto a destra nella barra laterale) la barra si riduce a una striscia stretta per lasciare più spazio ai dati. Nella striscia restano gli strumenti, divisi per cartella da una linea sottile, la guida e le sole connessioni aperte, mostrate con l'iniziale, il colore e un pallino verde se connesse.

## Tema chiaro o scuro

In fondo alla barra laterale, accanto al numero di versione, tre icone scelgono il tema:

- ☀ **chiaro**;
- ☾ **scuro**;
- 🖥 **sistema**: segue l'aspetto di macOS e cambia insieme a lui. È la scelta iniziale.

Con la barra laterale compatta c'è una sola icona: ogni clic passa al tema successivo. La scelta resta salvata su questo computer.

## Gesture del trackpad e zoom

- **Scorrere con due dita verso destra** sull'area di lavoro torna alla scheda vista prima, **verso sinistra** va avanti, come nelle pagine di Safari. Le stesse cose fanno <kbd>⌘</kbd> <kbd>[</kbd> e <kbd>⌘</kbd> <kbd>]</kbd> (nell'editor SQL quei tasti cambiano il rientro) e i tasti laterali del mouse. Se sotto le dita c'è qualcosa che scorre in orizzontale, come una tabella larga, scorre quella.
- **Pizzicare** (pinch) ingrandisce o rimpicciolisce tutta l'interfaccia, dal 70% al 160%; la dimensione viene ricordata. Da ⌘K: «Ingrandisci l'interfaccia», «Rimpicciolisci l'interfaccia», «Dimensione normale».

Le animazioni (menu, finestre, avvisi) sono brevi e si spengono se in macOS è attivo Accessibilità → Schermo → **Riduci movimento**.

## Scorciatoie da tastiera

Su Windows e Linux al posto di <kbd>⌘</kbd> si usa <kbd>Ctrl</kbd>.

### Generali

| Tasti | Azione |
|---|---|
| <kbd>⌘</kbd> <kbd>K</kbd> | Palette dei comandi: torna a una cosa già aperta, apre connessioni, tabelle, query salvate e strumenti scrivendo poche lettere |
| <kbd>⌃</kbd> <kbd>Tab</kbd> | Passa tra le cose aperte, dall'ultima usata: tieni premuto <kbd>⌃</kbd>, <kbd>Tab</kbd> per scorrere, rilascia per andarci ([Le cose aperte](#le-cose-aperte)) |
| <kbd>⌘</kbd> <kbd>B</kbd> | Mostra o nasconde la barra laterale |
| <kbd>⌘</kbd> <kbd>J</kbd> | Apre o chiude la chat dell'[Assistente](104-assistente.md) |
| <kbd>⌘</kbd> <kbd>I</kbd> | Nell'editor SQL e nel terminale: scrive la query o il comando con l'Assistente, senza eseguirlo |
| <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>H</kbd> | Torna alla Home |
| <kbd>⌘</kbd> <kbd>,</kbd> | Impostazioni |
| <kbd>⌘</kbd> <kbd>W</kbd> | Nei Testi chiude la scheda; altrove non fa niente (la finestra si chiude con il pulsante rosso) |
| Freccia **←** in alto a sinistra, tasto «indietro» del mouse | Torna alla schermata precedente ([Indietro](#indietro)) |
| <kbd>⌘</kbd> <kbd>[</kbd> / <kbd>⌘</kbd> <kbd>]</kbd>, swipe con due dita | Scheda precedente / successiva |
| <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>←</kbd> / <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>→</kbd> | Linguetta precedente / successiva del lato destro della vista affiancata ([Linguette del lato destro](#linguette-del-lato-destro)) |
| <kbd>⌘</kbd> <kbd>1</kbd> … <kbd>⌘</kbd> <kbd>9</kbd> | Linguetta di destra con quel numero (⌘9 l'ultima) nella vista affiancata |
| <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>N</kbd> | Apre un'altra finestra di Skipper ([Più finestre](#piu-finestre)) |
| <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>\</kbd> | Nasconde o mostra il lato destro della vista affiancata, senza chiudere le linguette ([Linguette del lato destro](#linguette-del-lato-destro)) |
| <kbd>⌘</kbd> <kbd>\</kbd> | Passa all'altro lato della vista affiancata, con la tastiera nel terminale o nell'editor dove l'avevi lasciata ([Vista affiancata](#vista-affiancata)) |
| Pinch sul trackpad | Zoom dell'interfaccia |
| <kbd>F1</kbd> oppure <kbd>⌘</kbd> <kbd>?</kbd> | Apre questa guida |
| Doppio clic su una connessione | La seleziona e si connette |
| Clic con il tasto centrale su una scheda | Chiude la scheda |
| <kbd>Esc</kbd> / <kbd>Invio</kbd> nelle finestre di conferma | Annulla / conferma |
| <kbd>Esc</kbd> nei menu del tasto destro | Chiude il menu |

### Palette dei comandi

| Tasti | Azione |
|---|---|
| <kbd>↑</kbd> <kbd>↓</kbd> | Sceglie la voce |
| <kbd>Invio</kbd> | Apre la voce scelta |
| <kbd>Esc</kbd> | Chiude la palette |

### Elenco tabelle e trascinamento

| Tasti | Azione |
|---|---|
| <kbd>⌘</kbd>-clic su una tabella | Aggiunge o toglie la tabella dalla selezione |
| <kbd>Shift</kbd>-clic su una tabella | Seleziona tutte le tabelle fra l'ultima cliccata e questa |
| <kbd>Esc</kbd> durante un trascinamento | Annulla il trascinamento, senza copiare nulla |

### Griglia dei dati

| Tasti | Azione |
|---|---|
| <kbd>↑</kbd> <kbd>↓</kbd> <kbd>←</kbd> <kbd>→</kbd> | Si sposta fra le celle (e seleziona la riga) |
| <kbd>Tab</kbd> | Passa alla cella a destra |
| <kbd>Invio</kbd> oppure <kbd>F2</kbd> | Modifica la cella (se la tabella è modificabile); anche il doppio clic. Per i valori lunghi o JSON porta nel pannello del valore in basso |
| <kbd>Invio</kbd> durante la modifica | Conferma il valore (le modifiche si applicano con «Applica») |
| <kbd>Esc</kbd> durante la modifica | Annulla la modifica della cella |
| <kbd>⌘</kbd>-clic sul numero di riga | Aggiunge o toglie la riga dalla selezione |
| <kbd>Shift</kbd>-clic sul numero di riga | Seleziona l'intervallo di righe |
| <kbd>Invio</kbd> nella barra dei filtri | Applica il filtro |
| <kbd>⌘</kbd> <kbd>Invio</kbd> nel pannello del valore | Aggiunge il valore modificato alle modifiche in sospeso |
| <kbd>Esc</kbd> nel pannello del valore | Torna al valore di partenza |

### Editor SQL e query multi-server

| Tasti | Azione |
|---|---|
| <kbd>⌘</kbd> <kbd>Invio</kbd> | Esegue la query, o solo la parte selezionata (anche nella query multi-server) |
| <kbd>⌘</kbd> <kbd>S</kbd> | Salva la query nella libreria |

### Redis

| Tasti | Azione |
|---|---|
| <kbd>⌘</kbd> <kbd>F</kbd> | Cerca dentro il valore della chiave aperta |
| <kbd>Invio</kbd> / <kbd>Shift</kbd> <kbd>Invio</kbd> nella ricerca | Risultato successivo / precedente |
| <kbd>Esc</kbd> nella ricerca | Svuota la ricerca |
| <kbd>⌘</kbd> <kbd>S</kbd> nell'editor del valore | Salva il valore modificato |
| <kbd>Invio</kbd> nella console | Esegue il comando |
| <kbd>↑</kbd> <kbd>↓</kbd> nella console | Comandi precedenti / successivi |
| <kbd>Ctrl</kbd> <kbd>L</kbd> nella console | Pulisce la console |

## Questa guida

La guida si apre dalla voce **Guida** in fondo alla barra laterale, con <kbd>F1</kbd>, oppure dai piccoli **?** presenti nelle schermate principali, che portano direttamente al paragrafo giusto. A sinistra trovi l'indice e la ricerca: scrivi una o più parole e premi <kbd>Invio</kbd> per aprire il primo risultato. In fondo all'indice, **Come è fatto Skipper** raccoglie la documentazione tecnica (architettura, convenzioni, sicurezza, sviluppo e rilascio) per chi lavora sull'app; nella ricerca questi risultati vengono dopo quelli del manuale, con l'etichetta «Tecnico».

## Novità e versione

Sotto la voce **Guida** è indicata la versione di Skipper: un clic mostra le [novità](../../CHANGELOG.md) di quella versione. L'elenco completo, versione per versione, è nell'ultimo capitolo della guida, **Novità**.

### Tutorial delle novità

Alla prima apertura di una nuova versione si apre da solo un breve **tutorial** a schede con le novità: **Avanti** e **Indietro** (o le frecce <kbd>←</kbd> <kbd>→</kbd>), **Salta** o <kbd>Esc</kbd> per chiuderlo, e ogni scheda ha un link al capitolo della guida che ne parla. Si vede una volta sola per versione; spuntando **Non mostrare più dopo un aggiornamento** non si apre più da solo (si riattiva in [Impostazioni](14-impostazioni.md#avvio-e-comportamento)). Se lo chiudi senza guardarlo, sotto la voce Guida resta l'avviso «Aggiornato alla vX.Y.Z · Vedi le novità».

I tutorial di tutte le versioni che ne hanno uno restano nella **Guida**, in cima alla colonna di sinistra: **Novità della …** apre quello dell'ultima versione, **Precedenti** elenca gli altri. Sono anche nel capitolo **Novità** con il link «Rivedi il tutorial» sotto il titolo della versione: se non ricordi bene come funziona qualcosa, lo rivedi da lì.
