# Node-RED

Una risorsa **Node-RED** è il Node-RED di un server: di solito quello sulla porta `1880` del server, oppure quello di un PC della rete del cliente che il server vede. Skipper apre l'**editor dei flussi** dentro di sé, passando per la connessione SSH al server: non serve aprire la porta 1880 né creare un [tunnel](0955-tunnel.md) a mano. Gli agenti e il [Claude Code del Mac](103-agenti.md#accesso-da-claude-code) possono leggere i flussi e **proporre modifiche**: il deploy parte solo quando lo approvi, e prima Skipper salva una copia dei flussi.

## Aggiungere Node-RED

Dalla Panoramica del server, **Aggiungi risorsa** e tipo **Node-RED (flussi)**:

- **Host** e **Porta**: come li vede il server. `127.0.0.1` e `1880` sono il Node-RED del server stesso; per un PC della rete del cliente scrivi il suo indirizzo, per esempio `192.168.1.69`.
- **Utente** e **Password**: servono solo se Node-RED chiede l'accesso (`adminAuth` in `settings.js`). Senza, lasciali vuoti. La password resta nel portachiavi del Mac.
- **Porta su questo computer**: l'editor si apre all'indirizzo `127.0.0.1` con questa porta, sempre la stessa, così ricorda l'accesso e le preferenze dell'editor. Lasciala vuota: al salvataggio Skipper sceglie la prima libera da `11880`. Non può essere quella di un altro Node-RED o di un tunnel.
- **Percorso dell'editor**: solo se in `settings.js` c'è un `httpAdminRoot` diverso da `/` (per esempio `/admin`).
- **Servizio sul server**: l'unità systemd o il container Docker che fa girare Node-RED, per **Log** e **Riavvia**. Lascialo su *automatico*: per il Node-RED del server stesso Skipper lo cerca quando apri l'editor. **Rileva** lo cerca subito e lo scrive nel modulo, per correggerlo a mano.
- **HTTPS**, se Node-RED risponde in https. Attraverso il server il certificato non viene controllato, perché la connessione è già protetta dal canale SSH; senza SSH invece deve essere valido. Gli strumenti degli agenti funzionano in ogni caso, ma l'editor dentro Skipper si apre solo con un certificato valido per l'indirizzo: con uno autofirmato usa **Browser**, che ti chiede di accettarlo.

**Prova** controlla che risponda proprio Node-RED e dice la versione e se chiede l'accesso («con accesso (adminAuth)» o «senza accesso»). Con l'accesso, controlla anche utente e password.

## L'editor

Aprendo la risorsa compare l'editor di Node-RED, come nel browser. Funziona come una [pagina web](0935-pagine-web.md), ma non compare tra le Pagine web: la trovi solo nelle risorse del server. Zoom, **Affianca** e il [gestore password](0936-password.md) funzionano come per le altre pagine. Se Node-RED chiede l'accesso, la prima volta entra con utente e password e lascia che Skipper li ricordi: le volte dopo li compila lui.

Nella barra in alto:

- la versione di Node-RED, se chiede l'accesso, l'ultimo deploy che Skipper ha visto e l'indirizzo dell'editor su questo computer;
- **Browser** apre lo stesso indirizzo nel browser, che funziona finché la risorsa è connessa in Skipper;
- **Log** apre in basso il log di Node-RED dal vivo (il journal dell'unità o i log del container), con filtro e solo errori come nei [servizi](098-sistema-e-servizi.md); **Riavvia** riavvia Node-RED dopo una conferma (con sudo per systemd), ed è registrato nel log di produzione. Compaiono quando Skipper conosce il servizio, e anche quando Node-RED non risponde: allora sono sotto l'errore di connessione, per capire cosa è successo e riavviarlo;
- **Assistente** apre la [chat dell'Assistente](#agenti-e-claude-code) già su questo Node-RED;
- **Schermo intero** allarga l'editor a tutta la finestra e mette la finestra a schermo intero; **Esci** (o Esc, quando il cursore non è nell'editor) torna com'era;
- **Copie dei flussi** apre il pannello delle [copie](#copie-dei-flussi) a destra (si allarga trascinando il bordo);
- **Moduli** apre a destra i [moduli](#moduli) della palette.

## Agenti e Claude Code

Con l'accesso degli agenti acceso sul server e la risorsa **Disponibile agli agenti**, gli agenti sul server, l'Assistente e il Claude Code del Mac leggono i flussi:

- `nodered_flows`: i flussi (tab) e i subflow, con quanti nodi e di che tipo;
- `nodered_flow`: i nodi di un flusso, con i nodi di configurazione che usano (broker MQTT, server…), oppure solo alcuni nodi. Un flusso troppo grande arriva come elenco, e l'agente chiede i nodi che gli servono;
- `nodered_nodes`: i moduli installati, con l'ultima versione su npm, e i tipi di nodo che offrono;
- `nodered_debug`: cosa fanno i flussi, come nella barra Debug dell'editor: i messaggi dei nodi debug, gli errori e gli avvisi dei nodi, i nodi con lo stato rosso o giallo, e le ultime righe del log di Node-RED se Skipper conosce il servizio. Skipper ascolta Node-RED solo mentre la risorsa è aperta, e tiene gli ultimi 500 messaggi: quelli di prima non li conosce;
- `nodered_context`: le variabili di contesto (global, del flusso, del nodo), come nella barra Contesto dell'editor;
- `nodered_node_help`: la documentazione di un tipo di nodo, compresi quelli installati dalla palette e i moduli fatti da subflow (come sinlog-agent). Contiene l'aiuto della barra Aiuto dell'editor, le proprietà con i valori predefiniti e quelle obbligatorie, quante entrate e uscite ha, e quali nodi di configurazione esistenti può usare (broker, server…). Così l'agente configura un nodo che non conosce senza tirare a indovinare;
- `nodered_check`: controlla una modifica senza proporla, vedi sotto.

Come per i database, password, email e telefoni nei nodi, nei messaggi e nelle variabili arrivano mascherati con •••.

Per provare un flusso l'agente usa `nodered_inject`: preme il pulsante di un nodo inject, come nell'editor. Siccome un inject può scrivere su un database o muovere una macchina, lo approvi tu: la finestra mostra il nodo, il flusso e cosa manda. Se dopo l'anteprima il nodo è cambiato (un deploy dall'editor), Skipper non lo avvia. Poi l'agente legge il risultato con `nodered_debug`. È il modo con cui Claude controlla da solo una modifica appena approvata.

Se a un flusso serve un modulo che manca, o uno da aggiornare, l'agente lo propone con `propose_nodered_module`: approvando, Node-RED lo installa come da [Moduli](#moduli).

Per cambiare i flussi l'agente usa `propose_nodered`, una delle [modifiche proposte](103-agenti.md#modifiche-proposte): per il Claude Code del Mac serve **Propone modifiche**. L'agente manda solo i nodi che aggiunge o cambia, interi e con il loro id; quelli che non manda restano come sono. Per togliere nodi, flussi o subflow ne elenca gli id. In Skipper si apre la finestra della proposta, con il motivo e, flusso per flusso, i nodi nuovi, quelli rimossi e le proprietà cambiate (prima in rosso, dopo in verde). Gli spostamenti contano solo se un nodo non cambia nient'altro.

Prima di mostrarti la proposta Skipper la **controlla**, e lo stesso fa `nodered_check` senza proporre niente:

- **blocca la proposta**:
  - un tipo di nodo che questo Node-RED non ha: col deploy si fermerebbero *tutti* i flussi, non solo quello cambiato;
  - un filo verso un nodo che non esiste;
  - un id ripetuto.

  Contano solo i problemi che porta la modifica: un filo rotto che c'era già non blocca niente. L'agente riceve l'errore, con i tipi simili installati, e corregge;
- **avvisa**, nella finestra della proposta:
  - uscite che non corrispondono ai fili;
  - proprietà obbligatorie vuote;
  - un nodo di configurazione che non c'è o è del tipo sbagliato;
- **sistema**: i nodi nuovi senza posizione vengono messi a destra di quelli che ci sono, in colonna seguendo i fili.

Approvando, Skipper salva una copia dei flussi e fa il deploy, e ripartono solo i flussi modificati. Pubblica esattamente quello che hai visto nella finestra: se nel frattempo qualcuno ha fatto un deploy dall'editor, Node-RED lo rifiuta, non cambia nulla e l'agente deve rileggere e riproporre. Gli agenti non possono toccare le **credenziali** dei nodi (password di broker e database): quelle si inseriscono nell'editor.

Non serve un agente sul server: il Claude Code del Mac, aperto in qualunque cartella, usa Skipper per arrivare a Node-RED. Basta chiedergli per esempio «nel Node-RED di cliente-X, nel flusso Ricette, aggiungi un inject ogni minuto».

Dentro Skipper, **Assistente** nella barra dell'editor apre la chat dell'Assistente sapendo già di quale server e di quale Node-RED si parla: scrivi cosa cambiare e lui legge i flussi e propone. Non vede quale flusso hai aperto nell'editor: nominalo tu. Dopo l'approvazione ricarica l'editor per vedere la modifica. Il pulsante è spento se la risorsa non è disponibile agli agenti o se l'Assistente è disattivato.

Una risorsa in **Sola lettura** non accetta proposte, inject né ripristini.

### Node-RED di prova

Per un Node-RED dove si costruisce e si prova, per esempio un container di sviluppo o di test, spunta **Node-RED di prova** nella risorsa. Lì gli agenti, l'Assistente e Claude Code lavorano da soli, senza chiederti niente:

- pubblicano le modifiche ai flussi;
- avviano gli inject;
- lanciano i [test](#test-dei-flussi).

Ogni modifica compare in una notifica e si salva tra le [Copie dei flussi](#copie-dei-flussi). Di queste copie automatiche se ne tengono al massimo 10, così non spingono fuori le altre. La risorsa porta l'etichetta **di prova**, sia nella pagina del server sia nella barra dell'editor.

Due cose chiedono comunque la tua approvazione:

- l'installazione dei moduli;
- qualsiasi cosa su un server o una risorsa di **produzione**, dove l'opzione non si può attivare.

## Test dei flussi

Un test di un flusso è una serie di **casi**. Ogni caso manda un messaggio in un nodo e dice cosa deve uscire da altri nodi: per esempio, con `payload` 21 dalla funzione «Raddoppia» deve uscire 42, e dalla seconda uscita niente. I test si salvano in Skipper, per ogni risorsa, e si rilanciano quando vuoi: dopo una modifica dicono subito se il flusso fa ancora quello che deve.

Di solito li scrive l'agente. Chiedi per esempio all'Assistente «scrivi i test del flusso Ricette, con i casi tipici e quelli limite». Lui legge il flusso, scrive i casi e li salva con `nodered_test_save`, poi li esegue con `nodered_test_run`. Se qualcosa non torna corregge il flusso e li rilancia. Una suite si può anche passare da un Node-RED all'altro: l'icona degli appunti la copia come JSON, **Importa** la aggiunge.

**Test** nella barra dell'editor mostra le suite, con l'esito dell'ultima esecuzione. Aprendone una vedi, per ogni caso fallito:

- che cosa non corrisponde, per esempio «msg.payload: atteso 42, arrivato 40»;
- i messaggi arrivati davvero;
- gli errori dei nodi.

**Esegui** la lancia: su un Node-RED di prova subito, altrimenti dopo una conferma.

Un test non tocca il flusso vero. Skipper ne fa una copia in un tab temporaneo «[test] …», manda i messaggi, guarda cosa esce e poi toglie il tab. Gli altri flussi non ripartono, e il tab non finisce tra le copie dei flussi. Nella copia:

- i nodi che ricevono dall'esterno sono spenti (`mqtt in`, `http in`, `tcp in`…) e gli inject non partono da soli;
- i nodi che scrivono fuori diventano **stub** che lasciano passare il messaggio (`mqtt out`, `http request`, `e-mail`, `file`, `exec`…). Così si controlla, per esempio, cosa avrebbe pubblicato un `mqtt out` senza pubblicarlo davvero;
- i collegamenti verso altri flussi sono tagliati;
- i subflow, compresi i moduli fatti da subflow come sinlog-agent, e i nodi che Skipper non conosce girano come sono. L'esito li elenca come **non isolati**, e nella richiesta di approvazione sono in rosso. Se parlano con l'esterno, l'agente li mette tra gli stub della suite.

Il contesto `flow` della copia è suo, quello `global` invece è condiviso con i flussi veri. In **produzione** i test non si eseguono: prima si [copia il flusso su un Node-RED di prova](#copia-su-un-node-red-di-prova).

## Copia su un Node-RED di prova

Per modificare e provare un flusso di produzione senza toccarlo, lo copi su un [Node-RED di prova](#node-red-di-prova), per esempio un container sul tuo computer o su un server di test. **Copia su prova** nella barra dell'editor chiede il flusso e il Node-RED di destinazione; gli agenti fanno lo stesso con `nodered_copy_flow`. Il Node-RED da cui copi viene solo letto.

Con il flusso arrivano:

- i **subflow** che usa, anche quelli dentro altri subflow;
- i **nodi di configurazione** che usa (broker MQTT, database, TLS…). Quelli che la destinazione ha già, con lo stesso id o con lo stesso tipo e nome, si riusano con le loro impostazioni: così il flusso di prova parla con il broker di prova. Gli altri si copiano **senza credenziali**, perché Node-RED non le restituisce: password e token vanno inseriti nell'editor della destinazione.

Prima di pubblicare, Skipper controlla che la destinazione abbia tutti i tipi di nodo usati. Se manca un modulo la copia non parte e l'errore dice quale, con la versione che ha la sorgente: si installa da **Moduli** o lo propone l'agente con `propose_nodered_module`.

Copiando di nuovo lo stesso flusso, la copia si aggiorna: gli id restano quelli dell'originale e i nodi che l'originale non ha più vengono tolti. Prima di ogni copia si salva una copia dei flussi della destinazione, tra le [Copie dei flussi](#copie-dei-flussi).

Il giro tipico con l'Assistente: «copia il flusso Forni sul Node-RED di prova, scrivi i test, sistema il calcolo della media e quando i test passano proponi la stessa modifica in produzione». La modifica sul Node-RED vero passa comunque dalla tua approvazione.

## Copie dei flussi

A ogni deploy Skipper salva i flussi com'erano prima:

- i deploy fatti da Skipper (una proposta approvata, un ripristino), sempre;
- i deploy fatti dall'**editor**, tuo o di un collega, mentre la risorsa è aperta in Skipper: Skipper ascolta Node-RED e se ne accorge;
- i deploy fatti mentre Skipper non era collegato: alla prima apertura dopo, Skipper vede che i flussi sono cambiati e salva quelli che aveva visto l'ultima volta («Deploy fuori da Skipper»).

Le copie restano su questo computer, le ultime 30 per risorsa, e si vedono in **Copie dei flussi**: data, di chi è la modifica che è seguita (deploy dall'editor, Claude Code, l'Assistente, un agente, un ripristino), il motivo, quanti flussi e nodi. **Cosa è cambiato** mostra, flusso per flusso come nella finestra della proposta, cosa ha cambiato quel deploy. Per la copia più recente il confronto è con i flussi di adesso, quindi comprende anche i deploy fatti dall'editor dopo.

**Ripristina** pubblica di nuovo i flussi di quella copia; i flussi di adesso diventano a loro volta una copia, quindi anche il ripristino si annulla. Dopo il ripristino ricarica l'editor per vederlo.

> [!NOTE]
> Node-RED non restituisce mai le credenziali dei nodi, quindi le copie non le contengono: un ripristino riporta nodi e impostazioni, le password restano quelle di adesso. Un nodo di configurazione cancellato e poi ripristinato torna senza password: reinseriscila nell'editor.

I deploy fatti quando Skipper è chiuso lasciano una sola copia, alla riapertura: i passaggi intermedi non li vede. Per quelli c'è anche il file `.flows.json.backup` sul server, che tiene il deploy precedente.

## Monitoraggio

Come un database, Node-RED si può **monitorare**: l'occhio nella Panoramica del server o **Monitora** dal tasto destro sulla risorsa. I [controlli in background](11-multi-cliente.md) verificano che Node-RED risponda (con l'accesso, se lo chiede), e se si ferma arriva l'avviso come per un database giù: notifica, ntfy o Google Chat secondo le impostazioni. Sui server di produzione con il tag `sinlog` è monitorato da subito.

## Moduli

**Moduli** elenca i moduli della palette installati, con la versione e i tipi di nodo che offrono (si filtrano per nome o tipo). Dove su npm c'è una versione più nuova compare il pulsante con quella versione: un clic, la conferma, e Node-RED la scarica e la installa, come dal suo **Gestisci palette**. In cima c'è la versione di Node-RED e, se ce n'è una più nuova, quale: Node-RED stesso si aggiorna sul server, non da qui.

Per installare un modulo nuovo scrivi il nome del pacchetto npm (con `@versione` se non vuoi l'ultima) e **Installa**. I nodi di un modulo nuovo si usano subito; un modulo aggiornato invece si usa dopo il riavvio di Node-RED, e il pannello lo ricorda con **Riavvia**.

Serve che Node-RED possa scaricare da internet (npm) e che la palette sia modificabile (`editorTheme.palette.editable` non a `false`); se no l'errore di Node-RED lo dice e il modulo va installato a mano sul server. Sulle risorse di produzione la conferma è quella di produzione e l'installazione finisce nel log di produzione.
