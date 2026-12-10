# Strumenti multi-server

Questi strumenti lavorano su più connessioni insieme: la **Dashboard**, in cima alla barra laterale, la **Query multi-server** (cartella **Più server**), il **Confronto schemi** e il **Confronto dati** (cartella **Confronti e copie**). Nelle stesse cartelle ci sono anche i [Comandi su più server](092-terminale.md#comandi-su-piu-server) e i [Profili di copia](08-backup-e-trasferimenti.md#profili-di-copia), descritti nei loro capitoli. I risultati restano quando passi a una connessione e torni indietro.

Nella query multi-server e nei comandi su più server le risorse si scelgono con lo stesso selettore: filtro per nome, server, workspace o tag, «tutte»/«nessuna», una casella per selezionare un intero workspace.

## Dashboard

In cima alla Dashboard ci sono delle **pillole**: **Monitoraggio**, sempre la prima, è lo stato dei server descritto qui sotto; le altre sono le tue [dashboard personali](#dashboard-personali), con i dati dei servizi e dei portali che usi. La Dashboard si riapre sull'ultima pillola scelta.

Il **Monitoraggio** controlla lo stato delle risorse **monitorate** in un colpo solo. Il campo **Cerca** in alto filtra le schede per nome, server, workspace o tag (es. `sinlog`) e resta quello che hai scritto.

![La dashboard](img/dashboard.jpg)

**Controlla** (poi **Ricontrolla**) apre ogni risorsa monitorata fra quelle mostrate (via SSH dove configurato, 4 alla volta) ed esegue **solo letture**:

- raggiungibilità e latenza;
- code e job falliti (database);
- per Redis: memoria, client, chiavi espulse;
- la replica, per le connessioni MySQL con il tag `replica`.

Il **server** (se c'è SSH) si controlla **una volta sola**, anche se ha più risorse monitorate: dischi, carico, memoria, servizi systemd in errore, scadenza dei certificati HTTPS. Ha una sua scheda, con l'icona del server, prima delle sue risorse. Così un disco pieno su un server con tre database dà una notifica sola, e se il server non risponde in SSH le sue risorse non ti mandano tre notifiche in più per lo stesso motivo.

Ogni risorsa monitorata ha una scheda con bordo **verde** (ok), **giallo** (attenzione) o **rosso** (problemi). Esempi:

| Stato | Quando |
|---|---|
| Problemi | non raggiungibile, servizi in errore, container Docker con problemi (vedi [Docker](095-docker.md#monitoraggio)), disco oltre il 90%, carico oltre 2× le CPU, memoria libera sotto il 5%, replica ferma, certificato HTTPS scaduto o in scadenza entro 7 giorni |
| Attenzione | disco oltre l'85%, carico oltre le CPU, memoria libera sotto il 15%, certificato HTTPS in scadenza entro 21 giorni, più di 1000 job in coda, job falliti nelle ultime 24 ore, replica in ritardo oltre 5 minuti |

Le risorse non monitorate hanno una scheda più chiara, senza numeri né grafici: clic sull'occhio per monitorarle. Clic su una scheda per aprire la risorsa; la scheda del server apre il suo [Host](09-server-e-code.md#monitoraggio-del-server), con lo stesso stato, i grafici e gli ultimi 30 giorni. Sotto i numeri di ogni scheda ci sono i **grafici** di disco, carico, memoria libera, memoria Redis e job in coda nelle ultime 24 ore, 7 giorni o 30 giorni (passa il puntatore su una linea per leggere valore e ora; la linea tratteggiata è la soglia di attenzione). I grafici si riempiono con i controlli: quelli fatti a mano e quelli in background descritti sotto.

Nella scheda del server, **disco N%** apre lo [spazio su disco](096-spazio-disco.md) e **carico N×** o **mem. libera N%** aprono [CPU e memoria](097-cpu-memoria.md).

Se il disco più pieno cresce in modo costante, la scheda del server avvisa **«disco pieno fra circa N giorni»**, calcolato sull'andamento degli ultimi 7 giorni.

La scheda del server ha anche una **striscia delle ultime 24 ore** (una casella per ora: verde, gialla, rossa o grigia senza controlli), che compare pure accanto ai server nella Home.

### Stato negli ultimi 30 giorni

In [Host](09-server-e-code.md#monitoraggio-del-server), il riquadro **Monitoraggio** mostra gli **Ultimi 30 giorni** in una **heatmap**: una colonna per giorno (sotto, la data di ogni lunedì, come «13/11»), una riga per ora, colorata con lo stato peggiore di quell'ora fra il server e le sue risorse monitorate. Passa il puntatore su una casella per giorno, ora e stato. A destra ci sono la percentuale di ore senza problemi e la legenda dei colori. Le caselle grigie sono ore senza controlli (Mac spento, monitoraggio disattivato).

### Monitoraggio e notifiche

Le risorse **monitorate** (icona dell'occhio azzurra sulla scheda) vengono ricontrollate da sole in background, anche quando Skipper non è in primo piano. All'inizio sono monitorate le risorse di **produzione** con il tag `sinlog`; per aggiungerne o toglierne una, clic sull'occhio nella scheda o nella Panoramica del server, oppure tasto destro sulla risorsa nella barra laterale → **Monitora** / **Smetti di monitorare**. Smettendo di monitorare una risorsa i suoi grafici non si aggiornano più. La scelta è personale: non passa ai colleghi del team.

Nella riga **Monitoraggio** sotto il titolo scegli ogni quanto controllare (5, 15 o 30 minuti, oppure disattivata), se ricevere le **notifiche** e se Skipper deve restare nella barra dei menu quando chiudi la finestra.

Skipper manda una notifica di macOS quando una risorsa monitorata **peggiora** (da ok ad attenzione o problemi) e quando **torna a posto**. Per evitare falsi allarmi:

- un cambio di stato vale solo se si ripete in **due controlli consecutivi**: un singolo intoppo non fa partire nulla. Nel frattempo la scheda scrive «in attesa di conferma»;
- se quasi tutti i clienti non rispondono nello stesso momento, il problema è probabilmente da questa parte (rete, NetBird): arriva **una sola** notifica «Rete o NetBird non raggiungibili?» e una striscia gialla in cima alla dashboard;
- dopo che il Mac si risveglia dallo stop il primo controllo non manda notifiche, perché la rete potrebbe non essere ancora pronta;
- gli errori che richiedono te (host key da confermare, password o chiave rifiutata) non mandano notifiche: la scheda dice «Da sistemare aprendo la connessione».

Con la campanella sulla scheda puoi **silenziare** un cliente per 1 ora, 4 ore o fino a domani mattina. Viene anche segnalato, al massimo una volta al giorno, un disco che a questo ritmo si riempirà entro una settimana.

### Manutenzione

Per un intervento programmato metti il **server in manutenzione**: con la chiave inglese sulla sua scheda nella Dashboard, **Manutenzione…** nella Panoramica o in Host, tasto destro sul server nella barra laterale o da ⌘K. Scegli la durata (1, 2, 4, 8 ore o fino a domani mattina) e una nota facoltativa (es. «aggiornamento di PHP»).

Durante la manutenzione i controlli continuano e restano nei grafici, ma lo stato del server e delle sue risorse non viene giudicato: **niente notifiche** e niente messaggi [ntfy](#ntfy). Il server ha una chiave inglese azzurra nella barra laterale, con la scadenza al passaggio del puntatore. Alla scadenza il monitoraggio riprende da solo; **Termina la manutenzione** lo riprende subito.

### Manutenzione dal calendario

Con l'account Google collegato e un **Calendario delle manutenzioni** condiviso con il team (scelto in [Impostazioni → Google](14-impostazioni.md#google)), manutenzioni e calendario vanno nei due sensi:

- **da Skipper al calendario**: una manutenzione messa a mano diventa l'evento «🔧 [Server] nota», da ora alla fine. **Termina la manutenzione** accorcia l'evento a quel momento;
- **dal calendario a Skipper**: un evento con il nome del server tra parentesi quadre nel titolo, per esempio «[Initech] aggiornamento PHP» per giovedì dalle 22 alle 23, mette il server in manutenzione per quell'ora. Skipper legge il calendario ogni 5 minuti, per le prossime 24 ore. Spostando o cancellando l'evento la manutenzione si sposta o sparisce. Più server nello stesso evento: «[Initech] [Acme prod] riavvio». Il nome si scrive com'è in Skipper, maiuscole e minuscole non contano; senza parentesi («Riunione su Initech») non succede nulla.

Così una manutenzione messa da un collega vale anche sul tuo Skipper: niente allarmi alle 22:05 per un riavvio previsto. Una manutenzione programmata ha nella barra laterale la chiave inglese grigia, con inizio e fine al passaggio del puntatore; quando comincia diventa azzurra e l'inizio va su ntfy e Google Chat come una manutenzione messa a mano. Se c'è già una manutenzione messa a mano sullo stesso server, quella del calendario parte quando la prima finisce.

### ntfy

Skipper può pubblicare gli allarmi su un server **ntfy** (quello pubblico `https://ntfy.sh` o uno vostro), così arrivano anche sul telefono e ai colleghi che non hanno Skipper aperto. Si configura in **Impostazioni → Notifiche ntfy**:

1. **Server ntfy** (l'indirizzo del tuo server, es. `https://ntfy.sh`: non c'è un server predefinito) e **token di accesso** dell'utente ntfy che può pubblicare (`tk_…`): il token va nel portachiavi del Mac.
2. In ogni server, nel campo **Topic ntfy** (Modifica server → SSH), i topic dove pubblicare, separati da virgola. I topic viaggiano con il server condiviso con il team. Un server senza topic non pubblica. Nello stesso riquadro, **Domini email del cliente** dice di quale server sono le [richieste da helpdesk](103-agenti.md#richieste-da-helpdesk) che arrivano da quei domini.
3. **Questo Mac pubblica su ntfy**: accendilo su **un solo Mac** del team, altrimenti ogni Skipper che monitora lo stesso server manda lo stesso messaggio.
4. **Cosa pubblicare**: problemi e attenzione, ritorno a posto, disco in esaurimento, [modalità brave](103-agenti.md#modalita-brave) (attivata, prolungata, revocata, scaduta), inizio e fine della manutenzione.
5. **Topic degli avvisi delle dashboard**: dove vanno gli [avvisi dei box](#avvisi-delle-dashboard) delle dashboard personali, che non hanno un server; vuoto, non vanno su ntfy. Seguono le caselle «problemi e attenzione» e «ritorno a posto».

**Invia prova** manda un messaggio su un topic, anche prima di accendere la pubblicazione.

I messaggi hanno titolo e testo come le notifiche di macOS, la priorità alta per i problemi e un'icona per tipo. L'avviso «Rete o NetBird non raggiungibili?» non si pubblica: in quel caso ntfy non sarebbe raggiungibile comunque.

**Attenzione**: pubblica il Mac. Se è spento, in stop o senza rete, non parte nessun messaggio. ntfy da Skipper **non sostituisce** un allarme mandato dal server stesso.

### Google Chat

Gli stessi allarmi possono arrivare in uno **spazio di Google Chat**, uno per workspace (per esempio lo spazio «SinLog» per i server del workspace SinLog), più uno **predefinito** per i workspace senza uno spazio proprio. Non serve l'account Google: ogni spazio ha un **webhook**. Si configura in **Impostazioni → Notifiche → Google Chat**:

1. In Google Chat, nello spazio: clic sul nome dello spazio → **App e integrazioni** → **Webhook** → **Aggiungi webhook** (nome «Skipper»), poi copia l'URL.
2. In Skipper incollalo accanto al workspace (o in **Predefinito**) e **Salva**: l'URL contiene la chiave dello spazio e va nel portachiavi del Mac, non nel team. **Prova** manda un messaggio di prova.
3. **Questo Mac pubblica su Google Chat**: come per ntfy, su **un solo Mac** del team.
4. **Cosa pubblicare**: problemi e attenzione, ritorno a posto, disco in esaurimento, modalità brave (chi l'ha accesa, fino a quando e perché; revoca e scadenza), inizio e fine della manutenzione.

Valgono le stesse regole di ntfy: niente messaggi durante la manutenzione, e se il Mac è spento non parte nulla.

### NetBird

Con l'API di NetBird, quando un server non risponde Skipper controlla se il suo **peer** è connesso. Si configura in **Impostazioni → NetBird**: indirizzo dell'API (`https://api.netbird.io` o quello del vostro management) e un **token personale** (basta un utente in sola lettura), salvato nel portachiavi. **Prova** dice quanti peer vede.

- Se il peer del server è offline, la scheda e la notifica dicono **«offline su NetBird (visto alle 14:32)»**: il server è spento o ha perso la rete, non è un problema dell'app.
- Se quasi nessun server risponde ma NetBird li vede tutti connessi, l'avviso «Rete o NetBird non raggiungibili?» suggerisce di controllare il **client NetBird di questo Mac**.
- In Host, nel riquadro **Monitoraggio**, c'è lo stato del peer: connesso o offline, IP, ultimo contatto, versione del client.

Il peer si trova dall'host SSH del server (IP `100.x`, nome o nome DNS di NetBird). Se non corrisponde, scrivilo nel campo **Peer NetBird** del server.

**Login scaduto.** Se il login del peer di un server è scaduto, NetBird lo stacca dalla rete finché qualcuno non rifà il login sul server. La scheda, la notifica e Host dicono **«login NetBird scaduto»** invece di «offline»: rifai il login sul server (`netbird up`) oppure, nella console di NetBird, togli la scadenza del login a quel peer.

#### Il client NetBird di questo Mac

Skipper legge anche lo stato del client NetBird del Mac (`netbird status`), senza token e senza attivare l'API:

- se il client è spento, chiede il login (sessione scaduta) o non raggiunge il management, in cima alla dashboard compare una **striscia rossa** con il motivo, e l'avviso «Rete o NetBird non raggiungibili?» lo ripete;
- in **Impostazioni → NetBird**, la riga **Client di questo Mac** mostra stato, IP, peer collegati e versione (**Aggiorna** lo rilegge);
- in Host, nel riquadro **Monitoraggio**, **Da questo Mac** dice come il Mac vede il peer: **diretto (P2P)** o **relay** (più lento), con la latenza. **Inattivo** non è un errore: NetBird apre il collegamento al primo uso.

#### Errori di connessione

Quando un server non risponde in SSH, in qualunque schermata (aprire una risorsa, File, Terminale, Git, agenti), il messaggio d'errore aggiunge cosa sa NetBird, in quest'ordine:

1. un problema del client di questo Mac («NetBird: il client NetBird di questo Mac richiede il login»);
2. il login del peer del server scaduto, o il peer offline con l'ora dell'ultimo contatto (serve l'API);
3. un host NetBird (`100.x` o `….netbird.cloud`) che non corrisponde a nessun peer;
4. il peer che il client del Mac non riesce a collegare.

Se NetBird non sa niente di utile, l'errore resta quello di SSH. Gli errori di host key e di credenziali non vengono toccati.

**Barra dei menu e Dock.** L'icona di Skipper nella barra dei menu mostra il numero di clienti con problemi o in attenzione. Il suo menu li elenca come «server / risorsa», così due risorse con lo stesso nome su server diversi si distinguono (clic per aprire la connessione) e ha **Dashboard**, **Controlla ora** ed **Esci da Skipper**. Sull'icona del Dock compare il numero di clienti con problemi. Se «resta nella barra dei menu» è attivo, chiudendo la finestra Skipper continua i controlli: la riapri dal menu o con un clic sull'icona del Dock. Per uscire davvero usa ⌘Q o **Esci da Skipper**. Accanto all'icona puoi mostrare anche i widget di CPU, memoria, rete, disco e batteria del Mac: vedi [Barra dei menu](14-impostazioni.md#barra-dei-menu).

Anche una **richiesta API** salvata può essere controllata: si attiva nelle sue Opzioni e compare nella sezione **API** della dashboard. Vedi [Controllo di salute](094-api.md#controllo-di-salute).

Le risorse monitorate con problemi hanno anche un'icona rossa (problemi) o gialla (attenzione) accanto al nome nella barra laterale.

Se le notifiche non compaiono, controlla che siano permesse in Impostazioni di Sistema → Notifiche → Skipper (e che non sia attiva la modalità Full immersion).

**Notifiche delle operazioni lunghe.** Se Skipper non è in primo piano ti avvisa anche quando finisce (o fallisce) un dump, un ripristino, un'esportazione o una copia durati più di 20 secondi, e una query durata più di 30 secondi.

## Dashboard personali

Accanto al Monitoraggio puoi tenere **quante dashboard vuoi** («Vendite», «Supporto clienti», «La mia settimana»), ognuna una griglia di box con tabelle, elenchi, numeri chiave e grafici. Non si configurano con dei moduli: le costruisce l'[Assistente](104-assistente.md#dashboard-personali) quando glielo chiedi in chat, per esempio:

- «Fammi una dashboard Vendite con gli ordini di oggi dal portale e il totale in un numero grande»
- «Aggiungi alla dashboard Supporto i ticket aperti per priorità, da Jira»
- «Nella dashboard La mia settimana metti le ore per progetto come grafico a barre»

Un box può mettere insieme più fonti:

- gli strumenti dei tuoi [server MCP](104-assistente.md#server-mcp) (solo quelli HTTP: i server SSE o avviati con un comando si usano solo dalla chat);
- le [ore lavorate](0939-ore-lavorate.md);
- le [Notizie](09375-notizie.md#con-l-assistente-claude-code-e-le-dashboard) delle tue categorie, per esempio un elenco delle ultime di «Finanza e mercati» con i link agli articoli;
- le richieste **GET** della tua raccolta personale di API, in [Questo Mac → API](094-api.md#dashboard-e-assistente), con i token nella cassaforte di Skipper.

Dopo averlo costruito Claude non serve più: Skipper rifà le chiamate da solo all'apertura della dashboard, con **Aggiorna** o ogni tot minuti (dal menu del box), senza consumare la quota. Si aggiornano da soli i box che leggono soltanto; gli altri partono con ▶. Questi aggiornamenti avvengono mentre la dashboard è aperta; per tenere d'occhio un dato anche quando non la guardi c'è l'[avviso](#avvisi-delle-dashboard).

I box funzionano come quelli di [Servizi MCP](0938-servizi-mcp.md#box-creati-dalla-chat): si spostano trascinandone la maniglia, dal loro menu si cambiano nome, dimensioni e aggiornamento, **Chiedi una modifica alla chat**, **Mostra la ricetta** e **Togli**; un box rotto mostra l'errore e **Sistemalo** lo rimanda all'Assistente. **Chat**, in alto, apre a lato la chat della dashboard, come nelle pagine di Servizi MCP: quello che scrivi lì riguarda sempre quella dashboard, e i box nuovi compaiono subito accanto, evidenziati per un momento (la dashboard scorre fino a loro). Mentre l'Assistente lavora, accanto al nome della dashboard c'è **L'Assistente sta lavorando…** con una barra animata sotto l'intestazione, anche a chat chiusa; un clic apre la chat.

Tabelle, elenchi e griglie di stato hanno i [filtri](0938-servizi-mcp.md#filtri) cliccabili sulle righe; la chat può colorare le celle secondo il valore ([colori a regole](0938-servizi-mcp.md#colori-a-regole)) e con il tasto destro su una riga le [chiedi qualcosa su quella riga](0938-servizi-mcp.md#chiedi-su-questa-riga). Su una dashboard vuota la chat è già aperta, con qualche idea da cui partire; il pannello si allarga trascinandone il bordo e, se lo spazio è poco (per esempio nella vista affiancata), prende tutta la larghezza finché non lo chiudi. Ogni dashboard ha la sua chat, che resta finché Skipper è aperto; **Nuova** ne comincia una nuova e **Riassumi** riparte da un riassunto di questa ([come funzionano](104-assistente.md#nuova-chat-e-riassunto)).

Si gestiscono anche senza chat:

- **+** dopo le pillole crea una dashboard vuota;
- dal menu di un box: **Duplica** (la copia subito dopo, con l'eventuale avviso sospeso) e **Sposta nella dashboard** (in un'altra delle tue dashboard, avviso compreso);
- tasto destro su una pillola: **Duplica** («Vendite (copia)», con copie di tutti i box e i loro avvisi sospesi, per non riceverli due volte), **Box tolti di recente…** (rimette un box tolto da te o dalla chat, com'era; gli ultimi 30), **Rinomina**, **Apri a lato** (nella [vista affiancata](01-introduzione.md#vista-affiancata), così ne vedi due insieme), **Sposta a sinistra/destra** ed **Elimina** (con i suoi box; richieste API e servizi MCP restano).

Le dashboard sono anche in ⌘K, con i loro box. Restano su questo Mac e non passano al team.

### Variabili

Una dashboard può avere in alto delle **variabili**: scelte rapide che valgono per tutti i box, come «Periodo: Oggi · Settimana · Mese», «Cliente» o «Gruppo». Le chiedi alla chat («aggiungi un selettore del periodo e usalo nei box degli ordini e delle ore») e lei le aggiunge e cambia i box che devono usarle. Quando scegli un valore, i box che le usano si aggiornano subito; gli altri restano com'erano.

- Fino a 5 valori la scelta è a pulsanti, oltre è un elenco; **Predefiniti** torna ai valori di partenza.
- Con <kbd>⌥</kbd> e un clic su una cella di una colonna che si chiama come una variabile (per esempio «Cliente») scegli quel valore per tutta la dashboard.
- La scelta resta su questo Mac. Gli **avvisi** usano sempre i valori predefiniti, perché girano anche a dashboard chiusa.
- I valori possibili sono solo quelli dell'elenco: verso le API dei portali non parte mai testo scritto a mano.

### Schermo intero

Il pulsante ⤢ in alto nella dashboard (o «… a schermo intero» in ⌘K) la mostra **a tutto schermo**, solo i box, per esempio su un monitor in ufficio. In alto una striscia sottile, che sparisce quando il mouse sta fermo, ha il nome, ‹ e › per passare alle altre dashboard, l'ora e due scelte che Skipper ricorda:

- **Ruota**: ogni 30 secondi, 1, 2 o 5 minuti passa alla dashboard successiva (nell'ordine delle pillole), con una barra viola che mostra quanto manca;
- **Aggiorna**: ogni 1, 5 o 15 minuti riesegue i box che si aggiornano da soli, anche quelli che di loro si aggiornano solo a mano.

<kbd>Esc</kbd> o ✕ escono e la finestra torna com'era. Skipper non impedisce lo stop del Mac: per un monitor sempre acceso regola il risparmio energia in Impostazioni di Sistema.

### Esportare e importare

Dal tasto destro di una pillola, **Esporta…** salva la dashboard in un file `.skipper-dashboard.json`, da tenere da parte o da passare a un collega. Nel file ci sono i box con le ricette, le viste, le misure e gli avvisi; i server MCP, le richieste API e gli ambienti sono indicati per nome. Non ci sono token né password: le ricette non ne contengono e i token restano nella cassaforte di Skipper.

**Importa da file…** (tasto destro su una pillola o su **+**) crea una dashboard nuova dal file («Vendite (importata)» se il nome c'è già). Ogni box cerca su questo Mac i server MCP e le richieste API con lo stesso nome; se ne manca uno, quel box non viene importato e il riepilogo dice quale e perché (per esempio: aggiungi prima il server MCP o fatti mandare anche le richieste API). Gli avvisi arrivano **sospesi**: li riattivi dal menu del box.

### Avvisi delle dashboard

Un box può avere un **avviso**: Skipper lo esegue da solo ogni tot minuti, **anche con la dashboard chiusa** e con la finestra chiusa, e ti avvisa quando succede qualcosa. Lo chiedi alla chat, con parole tue:

- «Avvisami se gli ordini di oggi sono meno di 10»
- «Fammi sapere quando compare un ticket urgente»
- «Tienimi d'occhio le ore: avvisami se oggi supero le 9»

La chat aggiunge al box la condizione (in JavaScript, come la trasformazione) e la prova subito: ti dice cosa vale adesso il dato e se l'avviso scatterebbe. Il controllo, ogni 15 minuti se non chiedi altro (da 5 minuti a un giorno), lo fa Skipper senza Claude, in un motore JavaScript isolato senza rete né file.

Quando la condizione diventa vera arriva:

- la **notifica di macOS** (se le notifiche del [Monitoraggio](#monitoraggio-e-notifiche) sono accese);
- un **pallino rosso** sulla pillola della dashboard, sulla sua linguetta nella vista affiancata e su **Dashboard** nella barra laterale; il box ha il bordo rosso e una striscia con il messaggio;
- il messaggio su [ntfy](#ntfy), nel **topic degli avvisi delle dashboard**, e su [Google Chat](#google-chat) (lo spazio predefinito), se questo Mac pubblica lì.

Avvisa **una volta sola** quando la condizione diventa vera e una quando torna a posto, non a ogni controllo. Se il box non riesce ad aggiornarsi (portale che non risponde, token scaduto) per tre volte di fila, ti avvisa anche di questo; nel frattempo la campanella del box ha un pallino giallo e, passandoci sopra, mostra l'errore.

La campanella nell'intestazione del box dice cosa controlla, ogni quanto e com'è andato l'ultimo controllo. Dal menu del box: **Controlla ora**, **Sospendi l'avviso** (e **Riattiva**) e **Togli l'avviso**; per cambiare la condizione chiedilo alla chat.

Qualche limite:

- i controlli girano finché Skipper è aperto, anche solo nella barra dei menu (**Resta nella barra dei menu** nelle impostazioni del Monitoraggio); a Mac spento o in stop non parte nulla;
- un avviso si mette solo su box che possono girare da soli: ore lavorate, richieste GET della raccolta API e strumenti MCP di sola lettura con il permesso **Sempre**. Se uno strumento è su **Chiedi**, la chat ti dice di cambiarlo in Servizi MCP → Strumenti;
- un clic sulla notifica di macOS non apre la dashboard: aprila tu, il pallino rosso ti dice dove guardare.

## Query multi-server

Esegue **la stessa query** su più database e unisce i risultati, con una prima colonna «cliente».

![Query multi-server](img/multi-query.jpg)

1. Seleziona le connessioni (sono preselezionate quelle con il tag `sinlog`).
2. Scrivi la query, per esempio `SELECT COUNT(*) AS falliti, MAX(failed_at) AS ultimo FROM failed_jobs`.
3. **Esegui su N** (o <kbd>⌘</kbd> <kbd>Invio</kbd>).

Il riepilogo mostra per ogni cliente quante righe ha restituito o l'errore.

> [!NOTE]
> Sono ammesse **solo letture**: una singola istruzione `SELECT`, `SHOW`, `EXPLAIN` o `WITH`. Ogni query gira inoltre in una transazione di sola lettura, sul database predefinito di ciascuna connessione.

Le query salvate per «tutte le connessioni» dall'editor SQL sono disponibili da **Query salvate**; **Salva** memorizza quella corrente.

## Confronto schemi

Confronta la struttura di due database (MySQL o PostgreSQL), per esempio un cliente con il database di riferimento.

1. Scegli **A (riferimento)** e **B (da confrontare)**, ognuno con il suo schema.
2. **Confronta**.

Vedi quante tabelle sono identiche, diverse, presenti solo in A o solo in B; per ogni tabella diversa le colonne e gli indici che mancano o differiscono, con i valori di A e B.

**Script suggerito per B** propone le istruzioni per allineare B ad A. È **solo testo**: non viene eseguito. Copialo, rivedilo e lancialo dall'editor SQL di B.

## Confronto dati

Confronta il **contenuto** di una tabella su due connessioni, riga per riga: per esempio la tabella delle impostazioni di un cliente con quella di riferimento, o produzione con sviluppo. Le righe vengono abbinate per **chiave primaria**, che deve essere la stessa nelle due tabelle.

Si apre in due modi:

- con il tasto destro su una tabella → **Confronta dati con ▸** e la connessione: il confronto si apre come **scheda della connessione** in cui sei (accanto alle tabelle aperte), con A e B già compilati; la chiudi con la × della scheda;
- dalla barra laterale (**Confronto dati**), come pagina a sé, per scegliere liberamente le due parti.

1. Scegli **A (riferimento)** e **B (da confrontare)**: connessione, schema e tabella (di solito la stessa).
2. Se serve, un **filtro** WHERE applicato a entrambe, per esempio solo le righe recenti.
3. **Confronta**. Durante la lettura vedi le righe lette; **Interrompi** la ferma.

Il risultato conta le righe **identiche**, **diverse**, **solo in A** e **solo in B**. Per le righe diverse mostra quali colonne cambiano, con il valore in A e quello in B. Le colonne presenti in una sola delle due tabelle non vengono confrontate e sono indicate sopra l'elenco.

I pulsanti **Allinea** usano la [copia rapida](08-backup-e-trasferimenti.md#copia-rapida) già compilata con le righe giuste:

- **A → B**: copia in B le righe che mancano e aggiorna quelle diverse;
- **B → A**: il contrario;
- **Elimina da B le righe solo in B** (o da A): mostra le istruzioni DELETE e chiede conferma.

Finita la copia il confronto riparte da solo. L'elenco mostra al massimo 1000 righe per tipo (i conteggi sono sempre esatti): con più differenze, allinea e ripeti.

La tabella A viene tenuta in memoria durante il confronto: oltre 5 milioni di righe Skipper chiede di aggiungere un filtro (per esempio per data o per intervallo di id) e di confrontare a pezzi.

Le tabelle vengono lette per intero (o con il filtro) senza bisogno che siano ordinate, quindi funziona anche fra MySQL e PostgreSQL. Fra database di tipo diverso però alcuni valori sono scritti in modo diverso (date, booleani, decimali) e possono risultare «diversi» anche se equivalenti: il confronto è pensato soprattutto fra database dello stesso tipo.

