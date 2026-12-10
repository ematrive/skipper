# Questo Mac

**Questo Mac**, nella barra laterale sotto Home, porta in Skipper il terminale, i file e un editor di testi del tuo Mac: puoi lavorare in locale come sui server, senza iTerm né Sublime Text. È sempre presente, non va configurato e non usa SSH.

![Questo Mac: il terminale locale](img/questo-mac.jpg)

La barra ha le stesse schede degli strumenti dei server, con le stesse icone e nello stesso ordine: **File**, **Terminale**, **Testi** (solo sul Mac), [**Host**](#host), [**Connessioni**](#connessioni) (solo sul Mac), [**Docker**](#docker), [**API**](#api) e [**Seriale**](0957-seriale.md) (solo sul Mac). Le schede si **riordinano trascinandole** e l'ordine è lo stesso per Questo Mac e per tutti i server: spostarne una qui la sposta anche nei server, e viceversa. Tasto destro → **Ripristina l'ordine predefinito** per tornare a quello di partenza.

## Affiancare il Mac a un server

Questo Mac si può tenere accanto a un server, per esempio il terminale locale vicino ai log o al database di un cliente:

- da un server, **Affianca** → **Questo Mac** (prima voce dell'elenco), oppure tasto destro su **Questo Mac** nella barra laterale → **Apri affiancato**, oppure ⌘K → **Affianca Questo Mac**: il Mac compare a destra;
- da Questo Mac, **Affianca** nella sua intestazione: scegli un server o una risorsa, che compare a destra.

La barra in mezzo si trascina come nella [vista affiancata](01-introduzione.md#vista-affiancata), la **×** del pannello di destra la chiude. Cliccando nella barra laterale quello che sta a destra, diventa attivo quel lato (non si scambiano più). Il terminale, i file e i testi del Mac restano gli stessi, ovunque stiano: niente si chiude né si riapre. Il Mac non può stare su tutti e due i lati.

## Host

**Host** è la panoramica del Mac, come quella dei server:

- **Acceso da**, **Carico** (1, 5 e 15 minuti, rispetto ai core), **Memoria usata**, **Swap usato** e **Disco più pieno**. Come sui server, un clic su carico, memoria o swap apre in basso [**CPU e memoria**](097-cpu-memoria.md) (chi usa la CPU e la RAM, app per app, ogni 3 secondi). Un clic sul disco apre [**Spazio su disco**](096-spazio-disco.md), che parte dalla cartella utente: in alto si sceglie un altro disco. Il pannello in basso si ridimensiona trascinando il bordo;
- la riga **Docker** con i container attivi, unhealthy o in riavvio, se Docker Desktop o OrbStack è installato: un clic apre la scheda Docker;
- i **grafici dal vivo** di CPU, memoria, rete e disco, un punto ogni 2 secondi, come sui server;
- i **servizi di Homebrew** (`brew services`: MySQL, Redis, nginx…) con il loro stato e i pulsanti **Avvia**, **Ferma** e **Riavvia**. Avvia e Ferma valgono anche per i login successivi, come `brew services start/stop`.

La panoramica si aggiorna ogni 30 secondi mentre è in primo piano. Mancano le parti che sui Mac non hanno senso: systemd, certificati HTTPS, log Laravel, aggiornamenti e riavvio necessario.

## Connessioni

**Connessioni** mostra con chi parlano le app del Mac, come il monitor di Little Snitch: solo in lettura, senza bloccare niente e senza chiedere la password.

- **A sinistra** le app con connessioni aperte, le più attive in cima: velocità in arrivo (↓) e in uscita (↑) e quante connessioni hanno per direzione. **Tutte le app** le mostra insieme. Le app sono raggruppate come in Monitoraggio Attività: gli «Helper» di Chrome stanno sotto Google Chrome.
- **A destra** le connessioni dell'app scelta:
  - **Direzione**: **Uscita** se l'ha aperta l'app, **Entrata** se è arrivata da fuori su una porta in cui l'app è in ascolto, **Ascolto** per le porte aperte (TCP) o legate per ricevere (UDP), con «tutte le interfacce» o «solo da questo Mac»;
  - **Host**: il nome dell'indirizzo remoto, letto dal DNS inverso del sistema (nessun servizio esterno), e l'indirizzo. Le connessioni attraverso NetBird sono segnate;
  - **Porta** (per quelle in entrata la porta del Mac su cui sono arrivate), protocollo (TCP, UDP, QUIC), stato, interfaccia, velocità, byte totali e **Prima volta**, cioè quando l'app ha usato quella destinazione la prima volta.
- **Filtri**: **Tutte**, **In uscita**, **In entrata**, **In ascolto**, la ricerca per app, host, indirizzo o porta, **Solo nuove** (comparse nelle ultime 24 ore, segnate «nuova»; funziona dal secondo giorno di storico, perché al primo ogni connessione è vista per la prima volta) e **Interne al Mac** per vedere anche le connessioni fra programmi del Mac (localhost), nascoste di partenza.

I dati si leggono con `nettop` ogni 3 secondi mentre la scheda è aperta: una connessione brevissima fra due letture può sfuggire. La colonna laterale si allarga trascinandone il bordo, le colonne della tabella trascinando le intestazioni.

**Storico** elenca ogni destinazione di ogni app degli ultimi 30 giorni, con prima e ultima volta e i byte scambiati (le connessioni interne al Mac non sono registrate). Si riempie mentre la scheda è aperta o con gli avvisi attivi.

**Avvisa per le nuove** manda una notifica del Mac quando un'app si collega a un servizio che non aveva mai contattato, apre una porta nuova o riceve una connessione da internet. Gli indirizzi diversi dello stesso servizio (per esempio i tanti server di Google, o indirizzi senza nome della stessa rete) contano come uno; la rete di casa o dell'ufficio e NetBird non generano avvisi, e nemmeno le porte alte (da 49152) che le app aprono a caso a ogni avvio. Al massimo due notifiche per app alla volta: le altre in una sola. Le prime 24 ore servono a imparare cosa fanno di solito le app e non avvisano. Con gli avvisi attivi le connessioni si leggono ogni 10 secondi anche a scheda chiusa (non a schermo bloccato). Scelta un'app, **Silenzia gli avvisi** la esclude.

Dal pannello del widget **Rete** della [barra dei menu](14-impostazioni.md#barra-dei-menu), **Apri Connessioni…** porta qui.

### Blocchi

**Blocchi** (terza vista della scheda, accanto ad **Adesso** e **Storico**) impedisce connessioni con pf, il firewall integrato di macOS. Si può bloccare:

- un **host** per nome (es. `ads.example.com`), in uscita, in entrata o in tutte e due le direzioni: il nome si traduce negli indirizzi del momento quando applichi, e la colonna **Indirizzi bloccati** li mostra. Attenzione ai siti dietro una CDN (Cloudflare, Akamai…): cambiano spesso indirizzo, e lo stesso indirizzo serve anche molti altri siti, che restano bloccati con lui. **Riapplica** risolve di nuovo i nomi;
- un **indirizzo o una rete** (`1.2.3.4`, `1.2.3.0/24`, anche IPv6);
- una **porta del Mac in entrata** (per esempio un server di sviluppo che non vuoi raggiungibile dalla rete);
- le connessioni **in entrata verso una sola app**, con il firewall delle applicazioni di macOS (quello di Impostazioni di Sistema → Rete → Firewall).

Per ognuno si scelgono protocollo (TCP, UDP o tutti) e porte (una, un intervallo come `1000-2000`, o tutte), più una nota. Le regole si aggiungono con **Aggiungi** oppure, più comodo, con il **tasto destro su una connessione** in **Adesso**: **Blocca … in uscita**, **Blocca l'indirizzo …**, **Blocca la porta … in entrata**, **Blocca in entrata solo …** (l'app).

**Limitare la banda** invece di bloccare: con **Aggiungi** → **Azione: Limita la banda**, o con il tasto destro su una connessione in uscita → **Limita la banda di …**, si danno a un host, un indirizzo o una rete un **download** e/o un **upload** massimi in Mbit/s (per esempio `2` o `0,5`). Il limite è condiviso da tutti gli indirizzi della regola e da tutte le app, e lascia passare tutto il resto: serve, per esempio, a non far occupare tutta la linea a un backup o a un aggiornamento durante una videochiamata. Si applica e si toglie come i blocchi; nella tabella la colonna **Azione** dice **Blocca** o **Limita ↓ … ↑ …**. Il limite è quello del Mac verso quell'host: la velocità vera può restare un po' sotto il valore scelto.

**Vale per tutto il Mac.** pf non distingue le app: un host bloccato non è raggiungibile da nessuna app. Solo in entrata si può bloccare una singola app. Per bloccare in uscita una sola app servirebbe un'estensione di sistema firmata, come quella di Little Snitch, che Skipper non ha.

Le regole non agiscono finché non premi **Applica**, che chiede la **password dell'amministratore del Mac**: serve una volta e non viene salvata. Le connessioni in uscita verso un host bloccato falliscono subito e quelle già aperte vengono chiuse; quelle in entrata vengono ignorate. Bloccare un host **in entrata** ferma anche le risposte alle connessioni che il Mac apre verso di lui: in pratica lo isola come **Entrambe**. In cima uno stato dice se i blocchi sono **attivi**, se ci sono **modifiche da applicare** o se **non sono attivi** perché il Mac è stato riavviato.

- **Disattiva tutto** è l'interruttore d'emergenza: toglie subito ogni blocco (le regole restano nell'elenco, spente) e riporta pf e il firewall delle applicazioni come li aveva trovati Skipper.
- **Mantieni dopo il riavvio**: pf dimentica le regole a ogni riavvio. Con questa spunta, alla prossima **Applica** Skipper installa un piccolo servizio di sistema che le ricarica all'avvio. Senza, dopo un riavvio lo stato diventa rosso e basta applicare di nuovo.
- **Riapplica** (con i blocchi già attivi) risolve di nuovo i nomi degli host e riaccende pf se un altro programma, per esempio un client VPN, l'ha spento.
- **Verifica** mostra cosa contengono davvero pf e il firewall delle applicazioni.
- **Rimuovi tutto** toglie i blocchi, cancella le regole e rimuove il servizio di avvio e i file di Skipper.

Per sicurezza **non si possono bloccare** questo Mac (localhost), NetBird (indirizzi 100.64.0.0/10), i server DNS del Mac e reti troppo ampie. Se una regola interromperebbe connessioni aperte di NetBird, SSH, Skipper o di una VPN, Skipper chiede conferma quando la aggiungi e di nuovo prima di applicarla, confrontando gli indirizzi di quel momento. Se una connessione resta aperta verso un indirizzo bloccato, è segnata **non bloccata**: vuol dire che un altro programma ha spento o svuotato pf; **Verifica** o **Applica** di nuovo.

Con blocchi attivi, il menu dell'icona di Skipper nella barra dei menu mostra **Blocchi di rete attivi** (un clic apre questa vista).

Se Skipper non rispondesse, i blocchi si tolgono dal Terminale con:

```
sudo pfctl -a com.apple/250.Connector -F all
```

Dettagli tecnici in [Produzione e sicurezza](12-sicurezza.md#blocchi-di-rete-del-mac).

## Docker

**Docker** gestisce i container del Mac (Docker Desktop o OrbStack) con le stesse funzioni dei [server](095-docker.md): container raggruppati per progetto compose, log in tempo reale, statistiche, dettagli, azioni (avvia, ferma, riavvia…), shell nel container (si apre nel terminale del Mac), immagini, volumi, reti e pulizia.

Se Docker non risponde, il messaggio chiede di avviare Docker Desktop o OrbStack. Su Questo Mac non ci sono conferme di produzione.

## API

**API** è lo stesso strumento dei [server](094-api.md), per le chiamate che partono dal Mac: servizi in sviluppo su `localhost`, ambienti di test, API pubbliche. Le richieste partono sempre in modo **diretto** (non c'è un server in mezzo); cartelle, ambienti, cronologia, importazione da curl o Postman e **Controllo di salute** funzionano come sui server. Le richieste di Questo Mac restano solo tue: non vengono condivise con il team.

## Seriale

**Seriale** collega Skipper alle porte seriali del Mac (adattatori USB-seriale) e ai server seriali di rete, per la console di uno switch, una scheda come Arduino o ESP32 o un PLC. È spiegata nel capitolo [Seriale](0957-seriale.md).

## Terminale

Il **Terminale** apre la tua shell del Mac (di solito zsh), nella cartella Inizio, con le stesse funzioni del [terminale dei server](092-terminale.md): più schede e terminali affiancati, ricerca, ⇧Invio per Claude Code, appunti, notifiche, comandi rapidi, registrazione, **tmux** (con `brew install tmux`) e **`cedit file`** per aprire un file nell'editor.

- Skipper legge il **PATH della tua shell** all'avvio (quello di `~/.zprofile` e `~/.zshrc`), così trovi i programmi di Homebrew come in iTerm: `tmux`, `php`, `claude`, `git`…
- `cedit` funziona sempre, anche in zsh e dentro tmux: Skipper mette un piccolo comando `cedit` all'inizio del PATH dei suoi terminali, senza toccare i tuoi file di configurazione.
- Le schede aperte si riaprono al riavvio (con «Riapri la sessione precedente»); con tmux ritrovi anche i programmi che giravano.
- Su Questo Mac non ci sono conferme di produzione.

## File

**File** mostra il disco del Mac partendo dalla cartella Inizio, con le stesse funzioni dei [file dei server](091-file.md): navigare, creare, rinominare, spostare, eliminare, permessi, trascinare dentro e fuori dal Finder, **editor** con formattazione, strumenti di testo, confronto e cronologia delle versioni. **Verifica PHP** usa il `php` del Mac, se è installato.

Il tasto destro ha in più le azioni del Finder:

- **Apri con**: le app che possono aprire il file, con la loro icona; in cima quella predefinita, la stessa del doppio clic nel Finder (per esempio Anteprima per un PDF, Excel per un .xlsx). **Altra app…** sceglie un'app qualsiasi da Applicazioni. **Apri / modifica** e il doppio clic restano nell'editor di Skipper.
- **Anteprima rapida**: l'anteprima del Mac, come la barra spaziatrice nel Finder (immagini, PDF, video, documenti Office), in una sua finestra.
- **Mostra nel Finder**: apre una finestra del Finder con il file selezionato (anche con più elementi selezionati).
- **Duplica**: una copia accanto all'originale, con il nome «nome copia» («nome copia 2» se c'è già), come nel Finder.
- **Comprimi**: uno .zip accanto all'originale («documento.pdf.zip», «cartella.zip»); con più elementi selezionati un solo «Archivio.zip».
- **Estrai** su un archivio (.zip, .tar.gz, .tgz…): lo apre accanto, come il doppio clic nel Finder (vedi [Comprimere ed estrarre](091-file.md#comprimere-ed-estrarre)).
- Tasto destro nello spazio vuoto: **Mostra la cartella nel Finder**.

**Elimina** sposta nel **Cestino** del Mac, non cancella: file e cartelle si ripristinano dal Finder (Cestino → tasto destro → Ripristina).

> [!NOTE]
> La prima volta che apri Scrivania, Documenti o Download, macOS chiede se Skipper può accedervi. Se hai risposto di no, lo cambi in Impostazioni di Sistema → Privacy e sicurezza → File e cartelle.

Dal menu **Apri terminale qui** dei File si apre il terminale del Mac in quella cartella; dal terminale **Mostra nei File** fa il contrario.

## Testi

**Testi** è un editor a schede, come Sublime Text, per i file del Mac e per i testi al volo (un JSON da sistemare, una query da tenere sotto mano). Gli appunti da conservare stanno meglio nelle [Note](0937-note.md), che si cercano da ⌘K e hanno i promemoria: **Salva come nota** (tasto destro sulla scheda, o **Altro**) porta un testo nelle Note. Per un testo senza nome la prima riga diventa il titolo; il codice finisce in un blocco formattato. La scheda resta com'era.

![Testi: più file in schede, formattazione e strumenti](img/testi.jpg)

- **⌘N** nuovo testo senza titolo; **⌘O** apri file del Mac; **⌘S** salva (un testo nuovo chiede dove), **⇧⌘S** salva con nome.
- Le schede si **riordinano trascinandole**, come quelle del terminale; l'ordine resta anche dopo un riavvio.
- Come in Sublime, un testo non salvato prende il nome dalla **prima riga** (finché è vuota resta «Senza titolo»): è il nome della scheda, quello che trovi con ⌘P e quello proposto quando lo salvi.
- **⌘P** apre veloce: scrivi poche lettere per trovare una scheda aperta, un file recente o un file della stessa cartella del testo attivo.
- **Dividi** apre una piccola tabella: passando col mouse scegli quante righe e colonne di pannelli (fino a 3 × 3: 2 o 3 affiancati, uno sopra l'altro, 2 × 2…), anche con le frecce e Invio. Da tastiera <kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>2</kbd> o <kbd>3</kbd> mettono due o tre pannelli affiancati, <kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>1</kbd> torna a uno (anche la casella in alto a sinistra, **Uno**). I pannelli nuovi mostrano **lo stesso testo**: puoi guardare più punti dello stesso file, ognuno con il suo cursore, e quello che scrivi in uno compare subito negli altri. Clicca una scheda per mostrare un altro testo nel pannello attivo (quello su cui hai cliccato, con il bordo azzurro): anche Salva, Formatta e Strumenti valgono per lui. Sulle schede in vista c'è il numero dei pannelli che le mostrano. Le linee tra i pannelli si trascinano, doppio clic le rimette a parti uguali. Formato, testi e proporzioni si ritrovano alla riapertura.
- Chiudi una scheda con **⌘W**, la **×** o il **clic centrale**; **⇧⌘T** riapre l'ultimo file chiuso. Doppio clic sulla barra delle schede: nuovo testo.
- **Tasto destro su una scheda**: **Salva**, **Salva con nome…**, **Duplica** (una copia non salvata, accanto), **Apri a destra** e **Apri sotto** (il testo va in una colonna o in una riga di pannelli in più, fino a 3, e diventa il pannello attivo), **Nel pannello** (con la vista già divisa: il testo va nel pannello scelto), per i file salvati **Apri il terminale nella sua cartella**, **Mostra nei File**, **Copia il percorso** e **Ricarica dal disco**, poi **Chiudi**, **Chiudi le altre** (torna anche a un solo pannello), **Chiudi quelle a destra** (una sola conferma per tutti i testi con modifiche non salvate) e **Riapri l'ultimo chiuso**.
- **Versioni** (tasto destro sulla scheda, o **Altro**): come nelle [Note](0937-note.md#versioni-e-note-eliminate), Skipper tiene i testi precedenti dei testi non salvati e delle modifiche non ancora salvate su file. Si vedono a confronto con il testo di adesso e si ripristinano. Per un file ci sono anche le versioni sovrascritte sul disco dalla Cronologia.
- Un testo non salvato chiuso, o un file chiuso senza salvare le modifiche, si ritrova per 30 giorni in **Altro → Testi chiusi di recente…**. Lo stesso comando compare anche senza schede aperte. **Svuota** li cancella davvero, con le loro versioni.
- **Niente va perso**: alla riapertura di Skipper ritrovi tutte le schede, anche i testi mai salvati e le modifiche non salvate (il pallino ● sulla scheda). I file senza modifiche vengono riletti dal disco. I testi non salvati restano nel database locale di Skipper su questo Mac, **in chiaro**, e così le loro versioni e i testi chiusi. Se ci incolli password o il contenuto di un `.env`, chiudere la scheda non basta: quando hai finito, apri **Versioni…** e cancellale con il cestino, poi chiudi la scheda e svuota **Testi chiusi di recente**.
- Se un file aperto viene modificato fuori da Skipper (un altro programma, `git checkout` nel terminale), si ricarica da solo; se qui avevi modifiche non salvate, Skipper chiede se ricaricarlo o tenere le tue, e **⌘S** chiede conferma prima di sovrascrivere. La versione precedente resta comunque nella cronologia del file.
- La fine riga del file (LF o CRLF, in fondo a destra) si mantiene al salvataggio.
- In fondo: riga e colonna, quanto testo è selezionato, il percorso e il **linguaggio** (scelto dall'estensione, si può cambiare): da lui dipendono colori, **Formatta** (⇧⌥F) e i controlli di JSON, YAML, .env e CSV. Per i **CSV** accanto compaiono **Testo / Affiancato / Tabella**, come nell'[editor dei file](091-file.md#modificare-un-file), e a sinistra la colonna sotto il cursore e il separatore.
- **Strumenti** e le **scorciatoie di Sublime** (⌘D, ⇧⌘L, ⌘L, ⇧⌘D, ⌃⌘↑↓, ⌃J…) sono gli stessi dell'editor dei file: vedi [Strumenti di testo](091-file.md#strumenti-di-testo). La **(i)** in fondo a sinistra elenca le più utili, compresi i **più cursori**: <kbd>⌘</kbd> clic aggiunge un cursore, <kbd>⌥</kbd> e trascina seleziona a colonna (in verticale, un cursore su ogni riga; tenendo <kbd>⌥</kbd> il puntatore diventa una croce).
- **Rientro**: <kbd>⏎</kbd> e <kbd>Tab</kbd> rientrano come il resto del file, con i tab o con lo stesso numero di spazi. Quando incolli più righe, il blocco si sposta al livello del cursore e il rientro interno resta com'è. Il primo <kbd>⌘</kbd> <kbd>Z</kbd> lo riporta com'era incollato, il secondo lo toglie; con <kbd>⌥</kbd> <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>V</kbd> (**Modifica → Incolla e mantieni lo stile**) il testo entra subito così com'era copiato. Nei Diff e nei Log incollare non cambia nulla, perché lì gli spazi iniziali fanno parte del testo. **Strumenti → Rientra righe** (<kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>\</kbd>) rimette a posto il rientro delle righe selezionate, o di quella del cursore, secondo il linguaggio, senza riformattare il resto come fa **Formatta**. Un testo nuovo parte come **Testo**, che non ha regole di rientro: prima scegli il linguaggio in fondo a destra (per esempio JSON). Il rientro di un testo nuovo (tab o spazi, quanti) si decide quando ha almeno tre righe, per esempio dopo il primo incolla.
- **⋯** apre il terminale nella cartella del file, lo mostra nei File o ne copia il percorso.

Per aprire file dal Finder:

- **trascinali** sui Testi;
- tasto destro su un file → **Apri con → Skipper** (anche come app predefinita per un tipo di file: Ottieni informazioni → Apri con → Cambia tutto). Vale per l'app installata, non per la versione di sviluppo.
