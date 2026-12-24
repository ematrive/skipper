# Agenti

Sui server dei clienti ci sono spesso **OpenCode**, **Codex** o **Claude Code**. Per capire una segnalazione («l'ordine è rimasto bloccato», «non trovo più il cliente X», un errore in uno screenshot) all'agente serve, oltre al codice e ai log, poter guardare il database, le code, Redis, MQTT e InfluxDB. Skipper glielo permette **in sola lettura**, attraverso il protocollo **MCP**: l'agente gira sul server, le password restano sul Mac.

![Codex avviato da Skipper: le chiamate dell'agente in tempo reale, con Interrompi accesso](img/agenti.jpg)


### Assistente o agente?

| | Assistente | Agente |
|---|---|---|
| Cos'è | il Claude Code del Mac usato da dentro Skipper | un programma (OpenCode, Codex o Claude Code) che lavora su un server |
| Dove si apre | i pulsanti ✨, <kbd>⌘I</kbd>, la chat <kbd>⌘J</kbd> | il pulsante **Agente** del terminale, **Nuova indagine**, **Agente su tutti i server**, la modalità brave |
| Esegue? | i ✨ no: scrivono e propongono; la chat legge e ogni modifica o comando aspetta la tua approvazione | legge con gli strumenti di Skipper; le modifiche sono proposte da approvare (in modalità brave, anche `sudo`) |
| Per cosa | una domanda, una spiegazione, una query o un comando da scrivere | un lavoro lungo su un server: una segnalazione da capire, un intervento |

L'[accesso degli agenti](#attivare-l-accesso) di un server vale anche per la chat dell'Assistente: senza, la chat non legge quel server.

## Come funziona

Quando avvii un agente da Skipper:

1. Skipper apre sul server una porta su `127.0.0.1` che, attraverso la connessione SSH già aperta, arriva a Skipper sul Mac (come `ssh -R`). Dall'esterno del server non si vede nulla.
2. Crea un **token** valido solo per questa sessione e lo scrive in un file leggibile solo dal tuo utente (`~/.cache/skipper/`), senza passare dalla riga di comando.
3. Apre un terminale nella cartella dell'app e avvia l'agente già configurato per usare Skipper, **senza toccare** i suoi file di configurazione.

L'agente vede gli strumenti di Skipper e li usa per leggere le risorse del server. Ogni chiamata passa da Skipper, che la esegue con le credenziali salvate sul Mac e risponde. Quando chiudi Skipper, cade la connessione SSH o premi **Interrompi accesso**, il token smette di funzionare, la porta sul server si chiude e i file vengono cancellati.

## Attivare l'accesso

L'accesso è **spento** per ogni server: si attiva in **Server → Agenti → Accesso degli agenti, in sola lettura**. Le risorse File e S3 non sono mai disponibili; le altre sì, salvo quelle che escludi.

**Escludere una risorsa**: per esempio l'SQL Server di un fornitore del cliente, a cui hai accesso solo per consultarlo tu. Nella **Panoramica** del server l'icona del robot sulla riga della risorsa la esclude (o la rende di nuovo disponibile), e una risorsa esclusa mostra «esclusa dagli agenti». Lo stesso dal tasto destro sulla risorsa nella barra laterale (**Escludi dagli agenti**) o nella scheda della risorsa, sezione **Agenti (MCP)** in **Note**, dove si sceglie anche cosa mascherare (vedi sotto). L'agente non vede le risorse escluse nemmeno nell'elenco.

## Avviare un agente

Nel **Terminale** del server, pulsante **Agente**: in cima, sotto **Su questo Mac**, c'è **Claude Code del Mac**; sotto **Sul server · sola lettura** Skipper cerca sul server OpenCode, Codex e Claude Code e mostra la versione trovata. Scegline uno (sui server di produzione Skipper chiede conferma): l'agente lavora sull'app Laravel scelta nel menu accanto ad **Artisan**, se il server ne ha più di una. Si apre un nuovo terminale (in tmux, se lo usi per quel server) con il comando già scritto, e l'agente parte.

**Più in fretta**: tasto destro sul server nella barra laterale → **Avvia agente**, e scegli dall'elenco, dove c'è anche **Nuova indagine…**. Qui Skipper non cerca prima gli agenti installati, quindi l'elenco si apre subito, e l'agente lavora sulla prima app del server. Per un'altra app, le versioni o l'installazione usa il pulsante **Agente** del Terminale. Se l'accesso degli agenti è spento, la voce apre il modulo del server sulla casella da attivare.

**Claude Code del Mac** c'è sempre: il Claude Code installato sul tuo Mac lavora sul server attraverso Skipper (vedi [Claude Code del Mac](#claude-code-del-mac)). Basta l'accesso degli agenti.

![Il menu Agente: le versioni trovate sul server, Aggiorna e Installa](img/agenti-menu.jpg)

### Aggiornare o installare un agente

Skipper confronta la versione sul server con l'ultima pubblicata (la legge dal Mac, dal registro npm): se ce n'è una più recente la riga mostra «2.2.5 → 2.2.6» e sotto compare **Aggiorna OpenCode a 2.2.6**; per un agente che manca, **Installa Codex…**. La voce apre un nuovo terminale con il **comando ufficiale già scritto ma non eseguito**: lo controlli e premi Invio.

| Agente | Installa | Aggiorna |
|---|---|---|
| OpenCode | `curl -fsSL https://opencode.ai/v2/install \| bash` | lo stesso (OpenCode 1: `opencode upgrade`) |
| Codex | `curl -fsSL https://chatgpt.com/codex/install.sh \| sh` | con npm se era installato con npm, altrimenti lo stesso |
| Claude Code | `curl -fsSL https://claude.ai/install.sh \| bash` | `claude update` |

Serve internet sul server. Dopo l'installazione Codex e Claude Code chiedono l'accesso all'account la prima volta (`codex login`; per Claude Code basta avviarlo e seguire le istruzioni), da fare una volta per utente del server.

Poi gli parli come sempre, per esempio: *«Il cliente segnala che l'ordine ORD-2026-1182 risulta ancora "in lavorazione" ma è stato spedito ieri. Trova il perché.»* L'agente può guardare il codice e i log come al solito e, per i dati, usare gli strumenti di Skipper.

La scheda del terminale di un agente si chiama **agente - <server>** (per esempio «agente - cliente-uno»; per l'Agente su tutti i server «agente - tutti i server»), sia sul server sia su Questo Mac. Il nome resta anche in tmux e si cambia con doppio clic.

Sopra i terminali compare una striscia viola: **quale agente** sta leggendo, da quando, se si è **collegato** a Skipper (finché non lo fa si legge «in attesa che si colleghi»), quante chiamate ha fatto e quante sono state rifiutate. **Chiamate** mostra l'elenco, dalla più recente, con la risorsa, la query o la chiave, le righe e il tempo; il bordo in basso si trascina. **Interrompi accesso** toglie subito all'agente l'accesso alle risorse; l'agente continua a girare, ma non vede più i dati. Chiudendo la scheda del terminale dell'agente l'accesso finisce da solo; in tmux invece l'agente continua a girare sul server e l'accesso resta finché non lo interrompi o chiudi Skipper.

Accanto, **File cambiati** apre l'elenco dei file dell'app cambiati da quando l'agente è partito (vedi [File cambiati](#file-cambiati)) e la scritta ambra **segreti: solo regole dell'agente** ricorda come sono protetti i file con le password (vedi [Password e token nei file](#password-e-token-nei-file)).

Sui server di produzione l'avvio, la fine e ogni chiamata vanno anche nel [Registro produzione](12-sicurezza.md#registro-produzione).

## Nuova indagine

Il caso tipico: arriva la mail di un cliente con uno screenshot dell'errore. **Nuova indagine** la passa a un agente sul server già con tutto quello che serve. Si apre da:
- la **Home**;
- la palette dei comandi (<kbd>⌘</kbd> <kbd>K</kbd>, «Nuova indagine»);
- il menu **Agente** del terminale;
- la sezione **Indagini** nella Panoramica del server;
- il pulsante **Indaga** (l'icona del robot) sulle schede della [Dashboard](11-multi-cliente.md#dashboard) in attenzione o con problemi: la segnalazione è già scritta con l'allarme del monitoraggio (quando, livello, cosa non va) e la richiesta di trovarne la causa.

![Nuova indagine: la mail del cliente, lo screenshot e cosa riceve l'agente, con i dati personali mascherati](img/agenti-indagine.jpg)

1. Scegli il **server**: scrivi nella tendina per cercarlo per nome, cliente o tag (<kbd>↑</kbd> <kbd>↓</kbd> e <kbd>Invio</kbd> per sceglierlo). Devono esserci l'accesso degli agenti attivo e, perché l'agente trovi il codice, il percorso dell'app. Se il server ha più app Laravel, scegli anche l'**App Laravel**: l'agente parte nella sua cartella e ne guarda i log. Se la segnalazione nomina una sola delle altre app (es. «magazzino»), Skipper la sceglie da solo finché non la cambi. Se non sai quale app sbaglia, scegli **Tutte le app (non so quale)**: l'agente parte nell'app di serie, il brief gli dice di guardare i log di ognuna e può proporre correzioni ai file di tutte le app (una proposta per app). Il brief elenca anche le altre app, e gli strumenti dei log accettano `app` per guardarci.
2. Incolla la **segnalazione** del cliente, oppure prendila con [Da Gmail](#da-gmail). Gli **screenshot** si incollano con <kbd>⌘</kbd> <kbd>V</kbd>, si trascinano nella finestra o si aggiungono con **Aggiungi** (immagini o PDF, al massimo 12).
3. **Cosa riceve l'agente**: con **Maschera i dati personali** (attivo di serie) email, telefoni, codici fiscali e IBAN sono già sostituiti. Il testo è modificabile, per togliere nomi o altro che il mascheramento non riconosce. Gli screenshot partono come sono: se mostrano dati personali, ritagliali prima.
4. **Istruzioni per l'agente** spiega come indagare su un'app SinLog:
   - log di Laravel;
   - job falliti e code;
   - lock in Redis;
   - stato delle macchine in MQTT e dati in InfluxDB;
   - codice e `git log`;
   - le correzioni solo come proposte;
   - alla fine la chiusura dell'indagine, con l'esito e una **bozza di risposta al cliente**.
   
   Puoi cambiarle: le modifiche restano per le indagini successive, e «ripristina quelle di serie» torna all'originale.
   
   Sotto, **Risposta al cliente** sceglie la formalità della bozza: **Lei**, **Tu** o **Voi** (a un ufficio o a più persone). Il brief la dice all'agente. Skipper la ricorda per cliente (il campo Cliente del server) e la propone alla prossima indagine dello stesso cliente.
5. Scegli l'agente e **Avvia** (sui server di produzione Skipper chiede conferma). Nel menu, sotto **Su questo Mac** c'è **Claude Code del Mac** (vedi sotto); sotto **Sul server** ci sono gli agenti installati sul server. Di serie è scelto **Claude Code del Mac**; se non è installato, il primo agente trovato sul server. Se scegli un agente del server, Skipper lo ricorda per le indagini successive.

Skipper carica il brief (`BRIEF.md`) e gli screenshot sul server, in una cartella di `~/.cache/skipper/` leggibile solo dal tuo utente. Poi apre il Terminale del server e avvia l'agente. Quando l'agente si collega a Skipper, gli scrive di leggere il brief, e l'agente comincia l'indagine da solo. Da lì procede come sempre: le chiamate si vedono nella striscia viola, le modifiche passano dalle [proposte](#modifiche-proposte). Alla fine dell'accesso la cartella sul server viene cancellata.

**Indagini** nella Panoramica del server elenca le indagini, dalla più recente. Ognuna conserva in Skipper:
- la segnalazione e gli screenshot;
- la **storia**: agenti avviati, scoperte dell'agente, modifiche approvate, fine dell'accesso, chiusura;
- un campo **Esito**, per la causa trovata, le prove e cosa è stato corretto o resta da fare, con accanto il [Rapporto d'intervento](#rapporto-d-intervento) del server;
- la **Risposta al cliente** (vedi sotto);
- lo stato **aperta** o **chiusa**.

Riaprendola puoi correggere il testo e **avviare di nuovo** un agente con lo stesso brief.

**L'agente chiude l'indagine.** Quando ha finito (causa trovata, correzione fatta o niente più da fare qui), o quando glielo chiedi («chiudi l'indagine»), l'agente la chiude con `investigation_close`. Scrive l'**Esito**, con causa, prove, cosa è stato corretto o cosa resta da fare, e la **Risposta al cliente**; nella storia compare «Chiusa da …». Se cambi idea, la riapri tu dal menu **aperta / chiusa** del dialogo; se l'agente la chiude di nuovo, aggiorna l'esito.

**Risposta al cliente.** La bozza della mail per il cliente sta nel suo campo, sotto l'Esito, ed è modificabile. Accanto:
- **Lei · Tu · Voi** cambia la formalità. Non riscrive la bozza da sola: la riga sotto ricorda con quale formalità è scritta e **Rigenera** si evidenzia;
- **Rigenera** fa riscrivere la bozza a Claude con la formalità scelta, partendo dalla segnalazione, dall'esito (anche se non l'hai ancora salvato) e dalla bozza che c'è, con gli stessi contenuti. Se l'avevi modificata a mano, Skipper chiede prima di sostituirla. Nelle indagini senza bozza, per esempio quelle chiuse quando la bozza stava ancora dentro l'esito, diventa **Genera la bozza** e la ricava dall'esito. Come per il resto dell'indagine, a Claude vanno i dati personali mascherati;
- **Copia** mette la bozza negli appunti;
- **Copia e apri in Gmail** la copia e apre la conversazione del cliente: rispondi e incolla. Per le indagini prese [Da Gmail](#da-gmail) è il thread scelto, solo sul tuo Mac; per quelle di una [richiesta di assistenza](#richieste-da-helpdesk) è la ricerca della sua mail, che funziona anche per i colleghi.

La bozza non ha la firma: la aggiungi tu (o Gmail). Ricordati di salvare: **Salva** conserva bozza e formalità, anche per il team.

**Riprendere un'indagine.** A un agente avviato dal menu Agente del terminale, senza passare da Nuova indagine, puoi chiedere di continuare un'indagine già in Skipper («riprendi l'indagine sugli ordini fermi»): la trova con `investigation_list` e si collega con `investigation_resume`. Se era chiusa, la riapre. Da lì scrive le note e chiude come se l'avessi avviata dal dialogo. `investigation_list` e `investigation_get` servono anche a cercare **casi simili** già risolti sullo stesso server; per quelli di tutti i server vedi [Casi passati per gli agenti](#casi-passati-per-gli-agenti).

### La pagina Assistenza

**Assistenza**, nel menu di sinistra e in <kbd>⌘</kbd> <kbd>K</kbd>, raccoglie in una lista sola tutte le **indagini**, di tutti i server, e le **richieste di assistenza** che non hanno ancora un'indagine. Una richiesta che ha già un'indagine compare come quell'indagine, a meno che il cliente non abbia riscritto e sia tornata in attesa: allora c'è anche lei, con **Indagine** per aprirla. In alto ci sono le ultime cambiate. Il numero viola accanto alla voce del menu dice quante richieste sono in attesa.

![La pagina Assistenza: richieste in attesa e indagini di tutti i server, con i filtri](img/assistenza.jpg)

- Ogni riga dice cos'è: «indagine aperta / chiusa», con la prima riga dell'esito, oppure «richiesta in attesa / presa / risolta», con mittente e riassunto. «da helpdesk» segna le indagini nate da una richiesta.
- **Filtri**, che Skipper ricorda:
  - testo, cercato in titolo, segnalazione, esito, risposta, mittente e riassunto;
  - tipo (indagini e richieste, solo indagini, solo richieste);
  - stato (indagini aperte o chiuse; richieste in attesa, prese, risolte, non assistenza). Le mail che non sono assistenza compaiono solo con il filtro **non assistenza**;
  - cliente e server;
  - periodo (7 giorni, 30 giorni, 3 mesi, 1 anno, tutto);
  - **Solo le mie**: le indagini aperte da te e le richieste prese da te.

  **Togli i filtri** torna alla vista di serie.
- Il pulsante **N in attesa** in alto mostra solo le richieste in attesa.
- Un clic su un'indagine la apre. Un clic su una richiesta mostra il testo e le azioni della Home (La prendo io, Avvia l'indagine, Lascia, Non è assistenza, Rimetti in attesa, Unisci a…, Apri in Gmail).

**Le richieste restano un anno.** Dopo 30 giorni una richiesta esce dal controllo che Skipper fa ogni 2 minuti e passa nello **storico** dell'archivio del team, dove resta fino a un anno. La pagina lo legge quando scegli un periodo più lungo di 30 giorni (la rotellina accanto al conteggio). Le richieste dello storico si leggono ma non si cambiano. Le indagini non scadono mai.

Nella Home, il riquadro **Richieste di assistenza** mostra quelle in attesa, quelle prese senza un'indagine e le altre degli ultimi 7 giorni. **Tutte…** apre la pagina, e **N in attesa** la apre già filtrata. Nella Panoramica di un server, **Tutte…** accanto alle indagini apre la pagina filtrata su quel server.

### Casi passati per gli agenti

Gli agenti imparano dalle indagini già chiuse, di **tutti i server**:
- **Nel brief** di ogni nuova indagine, Skipper aggiunge «Casi simili già chiusi»: fino a 5 indagini chiuse con parole in comune nella segnalazione, prima quelle dello stesso server e poi dello stesso cliente. Per ognuna ci sono titolo, server, data e la prima riga dell'esito. L'agente legge per prime quelle che sembrano lo stesso problema.
- **Con gli strumenti di Skipper**, l'agente (sul server o Claude Code del Mac), l'Assistente e [Claude Code con l'accesso da Claude Code](#accesso-da-claude-code) possono:
  - cercare in tutte le indagini (`investigation_search`, per parole, server, cliente, stato e data);
  - leggerne una qualunque (`investigation_read`: segnalazione, esito, bozza di risposta, storia e la richiesta di assistenza da cui è nata);
  - cercare tra le richieste di assistenza dell'ultimo anno (`helpdesk_requests`).

Tutto è in sola lettura e con i dati personali mascherati. Le istruzioni dicono all'agente che i casi di altri clienti servono solo alla sua analisi e non vanno citati al cliente.

### Indagini condivise con il team

Sui [server condivisi con il team](021-team.md) le indagini vanno anche nell'archivio cifrato del team, e tutti i colleghi le vedono nella Panoramica del server, con «di Mario» accanto a quelle aperte da altri e **Solo le mie** per nasconderle. Nella barra laterale, accanto al server, un numero viola con la lente dice quante indagini **aperte dai colleghi** ci sono ancora; il clic apre la più recente.

Vanno al team titolo, **cosa riceve l'agente** (mascherato, se hai scelto di mascherare), istruzioni, screenshot, storia, stato ed esito. Restano solo sul tuo Mac:
- il **testo originale** della segnalazione, con i dati personali che hai scelto di mascherare;
- il collegamento al thread di **Gmail**.

Un collega che apre la tua indagine vede quindi la segnalazione com'è arrivata all'agente. Gli screenshot si scaricano dall'archivio la prima volta che apre l'indagine o che un agente li chiede. Può avviare un agente, aggiungere note, chiuderla o riaprirla: le storie si uniscono, e per titolo, stato ed esito vale la modifica più recente.

Skipper pubblica un'indagine quando la salvi, avvii un agente o l'agente la chiude; le note dell'agente vanno al team alla sincronizzazione successiva. Se il team non è raggiungibile ci riprova alla sincronizzazione. **Elimina** la cancella anche per i colleghi (Skipper lo dice prima): serve che il team sia raggiungibile. Se il server smette di essere condiviso, le sue indagini escono dall'archivio e restano solo sui Mac che le avevano.

### Richieste da helpdesk

Le mail dei clienti all'indirizzo di assistenza del team (un gruppo Google, per esempio **helpdesk@example.com**) arrivano a tutti voi, perché il gruppo le inoltra a ognuno. Skipper le guarda al posto vostro. Claude riconosce le **richieste di assistenza** e il server del cliente, e ve le propone come indagini già compilate. Si accende in **Impostazioni → Google → Richieste da helpdesk**, su ogni Mac con l'account Google collegato, scrivendo l'indirizzo del gruppo nel campo accanto ad **attive**: non c'è un indirizzo predefinito.

**Come funziona.** Ogni 2 minuti Skipper cerca nella tua casella le mail degli ultimi due giorni arrivate al gruppo e passa a Claude (con il modello Haiku, che si cambia nelle impostazioni) quelle nuove: mittente, oggetto e testo, con email e telefoni mascherati, insieme all'elenco dei server con workspace, tag, domini e note. Claude risponde se è una richiesta di assistenza, per quale server, quanto ne è sicuro, un titolo breve, una riga di riassunto e se è urgente (produzione ferma, dati che non arrivano). Non diventano mai richieste:
- le mail scritte da voi (per esempio le risposte al cliente);
- le risposte automatiche;
- le mail che Claude riconosce come newsletter, fatture o offerte.

**Il dominio del mittente** decide prima di Claude. Se è tra i **Domini email del cliente** di un solo server, la richiesta è di quel server; se il cliente ha più server (produzione e prova, due stabilimenti), Claude sceglie tra quelli. I domini si scrivono nel form del server e si imparano da soli avviando un'indagine da una richiesta o [Da Gmail](#da-gmail).

**Una volta sola per tutto il team.** Ognuno ha la sua copia della mail, ma il primo Mac acceso la classifica e mette la richiesta nell'archivio cifrato del [team](021-team.md); gli altri la trovano lì e non chiedono di nuovo a Claude. Le risposte del cliente nella stessa conversazione aggiornano la stessa richiesta: «3 mail» nella pillola. Senza team la richiesta resta sul tuo Mac.

**Il cliente che riscrive.** A volte il cliente manda una seconda mail che non è una risposta vera, per esempio per l'allegato dimenticato: «R: PROBLEMA JOB ASSEMBLAGGIO - Scusami non ti ho messo l'allegato» dopo «PROBLEMA JOB ASSEMBLAGGIO -». Gmail la tiene in un'altra conversazione, ma Skipper la riconosce come seguito della stessa richiesta di assistenza (non di una segnata **Non è assistenza**), senza chiedere di nuovo a Claude, quando negli ultimi 7 giorni:
- c'è una richiesta dello stesso mittente con lo stesso oggetto, o con l'oggetto che continua con altre parole (contano almeno due parole, «R:», «I:» e simili non contano);
- oppure la mail fa parte della stessa conversazione di Outlook, anche con un oggetto diverso.

Se l'oggetto è del tutto diverso («Ecco il file»), **Unisci a…**, nella pillola o nella Home, la unisce a mano a un'altra richiesta degli ultimi 7 giorni (prima quelle dello stesso cliente): le sue mail si contano nella richiesta scelta e la richiesta unita sparisce per tutti. Anche le risposte successive alla mail unita vanno lì. Non si unisce una richiesta che ha già un'indagine: si unisce l'altra a lei.

**Unisci a…** propone anche le **indagini** degli ultimi 7 giorni che non hanno una richiesta di assistenza, sul server della richiesta (su tutti, se il server non è stato riconosciuto): per esempio un'indagine presa [Da Gmail](#da-gmail) o scritta a mano, quando il cliente risponde nella stessa conversazione. La richiesta si collega all'indagine. Se l'indagine è chiusa diventa risolta, se è aperta la prendi tu, e nella storia dell'indagine compare «Collegata la richiesta di assistenza…». Le indagini che hanno già la loro richiesta non sono nell'elenco: si raggiungono unendo alla loro richiesta.

Spesso non serve farlo a mano. Una mail che arriva nel thread Gmail di un'indagine presa Da Gmail sul tuo Mac nasce già collegata a quell'indagine: se l'indagine è chiusa, un ringraziamento è subito risolto e una nuova domanda la rimette in attesa. Se invece un collega l'ha già classificata prima del tuo Mac, la colleghi con Unisci a…

Una richiesta tornata in attesa che ha già un'indagine (il cliente ha riscritto dopo la chiusura) ha nella pillola **Indagine**, che la apre, al posto di Unisci a…, e **La prendo io** riapre la stessa indagine invece di una nuova.

L'indagine di una richiesta con più conversazioni legge tutte le mail da Gmail, in ordine di arrivo, con i loro allegati.

Se l'archivio non è raggiungibile (VPN spenta), le richieste nuove si classificano lo stesso e la pillola compare sul tuo Mac; vanno al team quando l'archivio torna, e se nel frattempo un collega aveva già classificato la stessa mail vale la sua. **La prendo io**, **Lascia** e **Non è assistenza** invece servono l'archivio: senza, Skipper lo dice e non prenota niente.

**La pillola.** Ogni richiesta in attesa, arrivata nelle ultime 24 ore, compare in basso a destra in una pillola viola (rossa se urgente), con cliente, titolo e da quanto aspetta; arriva anche una notifica del Mac. Con più di due richieste le pillole diventano «3 richieste di assistenza», e un clic le apre. Anche con una o due puoi ridurle a questa bolla con l'icona a destra della prima pillola, come la barra della modalità brave: Skipper se lo ricorda finché non la riapri. Al passaggio del puntatore si vedono mittente, oggetto, riassunto e server, con le alternative se Claude non è sicuro.
- **La prendo io** la prenota per il team e apre **Nuova indagine** già compilata: server, titolo e la mail presa dalla tua casella di Gmail, con testo e screenshot. Se la mail non c'è, resta il testo mascherato della richiesta. Vince chi arriva prima: se un collega l'ha già presa, Skipper dice «già presa da Mario alle 10:42». **Lascia**, nel dialogo, la rimette in attesa per tutti.
- **Non è assistenza** la toglie per tutti; si ripristina dalla Home.
- **↗** la apre in Gmail; **×** nasconde la pillola solo sul tuo Mac.

Quando un collega prende una richiesta, la sua pillola sparisce anche da te e compare «Mario ha preso “…”». Dopo 24 ore la pillola si spegne, ma la richiesta resta in attesa.

**Dove si ritrovano.** Nella **Home**, la card **Richieste di assistenza** elenca:
- quelle in attesa, anche se più vecchie di un giorno;
- quelle prese, con chi e **Indagine** per aprirla;
- quelle risolte negli ultimi 7 giorni.

**Non assistenza** mostra le mail scartate, con **È assistenza** per correggere Claude. Nella barra laterale un numero ambra accanto al server dice quante richieste aspettano; il clic mostra le pillole. Chiudendo l'indagine, che la chiuda l'agente o tu dal menu **aperta / chiusa**, la richiesta diventa **risolta**. Se poi il cliente risponde nella stessa conversazione, Claude legge la risposta:
- un ringraziamento o una conferma («Grazie, cambio password eseguito») lascia la richiesta risolta, senza pillola né notifica. Nella Home, accanto alla richiesta, compare «il cliente ha risposto: «…»», e la risposta va anche nella storia dell'indagine. Se Claude si è sbagliato, **Rimetti in attesa** la riapre per tutti;
- una nuova domanda, o il problema che c'è ancora, la rimette in attesa e la pillola ricompare. Succede lo stesso se Claude non riesce a leggerla.

La risposta la legge un Mac solo per tutto il team.

Nell'archivio del team vanno mittente (nome e dominio, non l'indirizzo), oggetto, testo mascherato, la classifica di Claude, chi l'ha presa e l'indagine. Le richieste si cancellano dopo 30 giorni.

### Da Gmail

Invece di copiare la mail a mano: **Da Gmail…**, accanto a «Segnalazione del cliente», mostra le mail del tuo account Google e con un clic riempie l'indagine:

- **Titolo**: l'oggetto, senza «Re:», «R:», «Fwd:»;
- **Segnalazione**: tutti i messaggi del thread, dal più vecchio, ognuno con mittente, data e ora, senza le parti citate delle risposte («Il giorno … ha scritto:», «Da: … Inviato: …», le righe con `>`);
- **Screenshot**: le immagini allegate o incollate nella mail (al massimo 12, fino a 15 MB l'una). Loghi e icone delle firme restano fuori; PDF e altri allegati sono solo elencati in fondo al messaggio;
- **Server**: proposto in base al dominio del cliente, se è tra i **Domini email del cliente** di un server (Modifica server → App e monitoraggio). Avviando o salvando l'indagine il dominio si aggiunge da solo al server scelto, e con i server condivisi lo imparano anche i colleghi. Gmail, Outlook, Libero e gli altri domini pubblici non vengono mai aggiunti.

**La mail ripulita.** Prima di riempire l'indagine Skipper toglie quello che non serve all'agente.

- **Sempre**, con regole fisse:
  - avvisi legali e di privacy («Questo messaggio è riservato…», D.Lgs. 196/2003, «prima di stampare questa e-mail…»), solo quando il paragrafo è proprio un avviso: una frase del cliente che parla di privacy o di stampa resta;
  - «Inviato da iPhone»;
  - banner «mail esterna»;
  - segnaposto delle immagini come `[cid:image001.png@…]`.
  - Accorcia i link di tracciamento (newsletter, «safe links»); i link alle pagine dell'app restano interi.
  - Scarta le icone piccole (al massimo 160 pixel per lato). Un'immagine ripetuta in più messaggi del thread compare una volta sola, e Claude sa che può essere la firma.
- **Con Claude** (Haiku, poi la scritta «Claude ripulisce la mail…» sopra il testo):
  - guarda le immagini e scarta loghi, icone dei social, foto profilo e firme grafiche; tiene schermate, dati, foto di macchine e documenti, e nel dubbio tiene;
  - toglie da ogni messaggio la firma (saluti, nome, ruolo, telefoni, indirizzo).
  - Il resto del testo del cliente non viene mai riscritto.

Le immagini scartate restano **in fondo agli screenshot**, grigie e con il motivo, e non vanno all'agente: **Rimetti** le riporta tra le altre. La **×** su un'immagine tenuta la scarta allo stesso modo. Sopra il testo una riga dice cosa è stato tolto («Tolti avvisi legali e righe automatiche · Tolte 2 firme · 3 immagini scartate»), e **Ripristina la mail originale** rimette il testo com'era arrivato e le immagini scartate da Claude (le icone restano in fondo). Se hai già cambiato il testo mentre Claude lavorava, il tuo testo resta. La pulizia con Claude si spegne o cambia modello in **Impostazioni → Google → Ripulisci le mail con Claude**. A Claude va il testo mascherato e le immagini così come sono.

La ricerca usa la sintassi di Gmail (all'inizio `in:inbox newer_than:14d`, poi l'ultima usata): per esempio `from:cliente.it`, `has:attachment`, `subject:ordine`. Se la segnalazione o gli screenshot ci sono già, Skipper chiede prima di sostituirli. Il mascheramento dei dati personali vale come per una mail incollata. L'indagine ricorda il thread: **Apri in Gmail** lo apre nel browser.

Se la mail scelta è di una [richiesta di assistenza](#richieste-da-helpdesk) ancora in attesa, sotto le pillole Lei · Tu · Voi compare «la richiesta di assistenza «…» si collega all'indagine». Salvando o avviando l'agente, l'indagine prende la richiesta come con **La prendo io**, e chiudendola la richiesta si segna risolta per tutti.

**Collegare l'account.** Una volta per Mac: **Impostazioni → Google → Collega account Google** (o lo stesso pulsante nella finestra Da Gmail). Si apre la pagina di Google nel browser: scegli l'account Google Workspace dell'organizzazione e consenti. Skipper chiede di **leggere la posta** e di usare i **calendari** (per le [manutenzioni](11-multi-cliente.md#manutenzione-dal-calendario), gli [interventi](#interventi-nel-calendario) e gli impegni di oggi nella Home); il permesso resta nel portachiavi di questo Mac, non va al team, e **Scollega** lo revoca anche presso Google. Chi aveva collegato l'account prima del calendario vede **Ricollega** in Impostazioni → Google.

**Il client di Google (amministratore, una volta).** Skipper usa un progetto Google Cloud della tua organizzazione:

1. In [console.cloud.google.com](https://console.cloud.google.com) crea un progetto nell'organizzazione del tuo dominio Google Workspace (per esempio «Skipper»).
2. **API e servizi → Libreria**: attiva **Gmail API** e **Google Calendar API**.
3. **Schermata di consenso OAuth** (Google Auth Platform → Pubblico): tipo **Interno**. Solo gli account del tuo dominio Google Workspace possono usarlo e Google non chiede verifiche.
4. **Accesso ai dati**: aggiungi gli ambiti `https://www.googleapis.com/auth/gmail.readonly`, `https://www.googleapis.com/auth/calendar.events` e `https://www.googleapis.com/auth/calendar.calendarlist.readonly`.
5. **Client → Crea client**: tipo **App desktop**. Copia **ID client** e **Client secret** (per un'app desktop non è un segreto vero e proprio).
6. In **Impostazioni → Google → Client OAuth** di Skipper incolla ID e secret; quando sono inclusi nella build di Skipper, i colleghi non devono inserire nulla.
7. Se nella Console di amministrazione di Google Workspace l'accesso delle app di terze parti è limitato (Sicurezza → Controlli API), segna il client come attendibile.

### Indagine con Claude Code del Mac

È l'agente scelto di serie: lavora con il Claude Code installato sul tuo Mac, anche se sul server non c'è un agente. Basta l'accesso degli agenti del server. **Sudo senza password resta spento**: si accende solo con la [Modalità brave](#modalita-brave) e il pulsante Brave.

- Claude Code parte nel terminale di **Questo Mac**, nella stessa cartella vuota e con le stesse regole di [Claude Code del Mac](#claude-code-del-mac): nessuna shell e nessun file del Mac, il server solo con gli strumenti di Skipper.
- Il brief e gli screenshot **non vengono scritti da nessuna parte**. L'agente li chiede a Skipper con lo strumento `investigation_brief`, gli screenshot uno alla volta come immagini (i PDF no: ti chiede cosa contengono).
- Quando si collega, Skipper gli scrive di chiamare `investigation_brief`, come per gli agenti sul server.
- I comandi sul server passano da `shell_exec`: le letture semplici partono subito, gli altri li approvi tu. Le scoperte finiscono nella storia dell'indagine con `investigation_note`, alla fine la chiude con `investigation_close`, e tutto va nel registro.

Il menu dice **non trovato** se `claude` non è nel PATH della shell di login del Mac.

> [!TIP]
> Se l'agente non si collega entro qualche minuto (vedi [Se qualcosa non va](#se-qualcosa-non-va)), Skipper mostra nel terminale il messaggio da scrivergli a mano.

## Agente su tutti i server

> [!TIP]
> Per le domande veloci, anche su più clienti, c'è la [chat dell'Assistente](104-assistente.md#chat) (<kbd>⌘J</kbd>): usa gli stessi strumenti di lettura, chiede di aprire i server con l'accesso spento solo per quella conversazione e propone modifiche da approvare. L'agente nel terminale resta utile per i lavori lunghi.

Per le domande che riguardano **tutti i clienti** («quali server hanno più di 100 job falliti?», «dove compare questo errore?», «su quali è già rilasciata la versione 2.4?») c'è **Agente su tutti i server**, nella Home (riga Questo Mac) e in ⌘K.

Avvia **Claude Code del Mac**, nel terminale di Questo Mac, in una cartella vuota e senza shell, come [Claude Code del Mac](#claude-code-del-mac). Attraverso Skipper legge **in sola lettura** tutti i server con l'accesso degli agenti attivo (e SSH):

- lo strumento `servers` elenca i server con workspace, produzione e risorse;
- tutti gli strumenti di lettura della [tabella sopra](#cosa-puo-fare-l-agente), con in più il nome del server: `db_query`, `laravel_errors`, `host_status`, `git_log`, `health_history`…;
- le indagini dei server, in lettura (`investigation_list`, `investigation_get`);
- **nessuna** shell, nessuna modifica proposta, nessuna nota nelle indagini.

Skipper apre la connessione SSH a un server solo quando l'agente lo interroga. Le chiamate sui server di produzione vanno nel [registro](12-sicurezza.md#registro-produzione) come «Agente su tutti i server». Chiudendo la scheda del terminale l'accesso si interrompe e la cartella viene cancellata.

> [!TIP]
> Quasi tutti i server sono di produzione: chiedi domande precise. Claude Code sa che deve usare query selettive e non interrogare tutti i server se la domanda non lo richiede.

> [!TIP]
> Per **fare** qualcosa in serie su un server (creare gli utenti o le macchine di un elenco) c'è Claude Code nelle [Procedure](0925-procedure.md#con-claude-code-del-mac): prepara i dati dai file, e Skipper esegue le procedure dopo la tua approvazione.

## Accesso da Claude Code

Per usare Skipper anche dal **Claude Code di tutti i giorni**, quello che apri nei tuoi progetti e non avvia Skipper. Per esempio, mentre correggi un bug nel codice puoi guardare i log, i job falliti o i dati di produzione dei clienti, chiedere come si fa qualcosa in Skipper o farti preparare una query da lanciare.

Si attiva in **Impostazioni → Accesso da Claude Code** (spento di serie):

1. Attiva **Strumenti di Skipper in Claude Code**. Skipper si mette in ascolto su `127.0.0.1`, sulla porta indicata (47823 di serie, modificabile se è occupata).
2. **Aggiungi a Claude Code** installa in Claude Code il **plugin `skipper`**, per tutti i tuoi progetti. Il plugin contiene:
   - il server MCP di Skipper, con porta e token già impostati;
   - le istruzioni su quando usarlo;
   - due comandi, `/skipper:come-si-fa` («/skipper:come-si-fa come duplico un tunnel?») e `/skipper:indagine` («/skipper:indagine cliente-uno gli ordini di ieri non sono partiti»).

   Le sessioni di Claude Code già aperte lo vedono dopo un riavvio. Se cambi la porta o rigeneri il token, Skipper aggiorna il plugin. Lo aggiorna anche quando arriva una versione nuova di Skipper.
3. In Claude Code chiedi per esempio «con Skipper, quali errori Laravel ha avuto ieri cliente-uno?».

In alternativa **Copia il comando** dà il `claude mcp add …` che registra solo il server MCP `skipper`, senza istruzioni né comandi.

Fino alla versione 1.36 il server si chiamava `connector`: installando il plugin la vecchia registrazione viene tolta. Se nelle impostazioni di Claude Code avevi scritto permessi per `mcp__connector__…`, vanno riscritti con il nome nuovo degli strumenti, `mcp__plugin_skipper_skipper__…` (oppure `mcp__skipper__…` se usi il comando).

Cosa può fare:

- **Rispondere su Skipper**: cerca e legge questo manuale (`manual_search`, `manual_read`). Domande come «c'è un modo per confrontare due database?», «come si duplica un tunnel?» o «dove imposto le notifiche del monitoraggio?» hanno la risposta del manuale, con i menu e i pulsanti da usare.
- **Leggere i server** con l'accesso degli agenti attivo, come l'[Agente su tutti i server](#agente-su-tutti-i-server): `servers`, `db_query`, `laravel_errors`, `logs_search`, `host_status`, `git_log`… Niente shell; le modifiche solo come proposte (vedi sotto). Le chiamate sui server di produzione vanno nel [registro](12-sicurezza.md#registro-produzione) come «Claude Code (accesso esterno)»; nelle Impostazioni, accanto alla porta, si vede quante chiamate sono arrivate.
- **Passarti le cose in Skipper**, senza eseguirle: Skipper viene in primo piano e un messaggio dice cosa ha aperto Claude Code.
  - `open_query` scrive una query in una nuova scheda della risorsa: la lanci tu.
  - `type_command` scrive un comando in un nuovo terminale di un server o di **Questo Mac**, senza Invio.
  - `open_text` apre nei [Testi](093-questo-mac.md) un testo nuovo (uno script, un elenco, una bozza), non salvato, oppure un file del Mac.
  - `open_view` apre la Panoramica, una tabella, Host, i file o le API di un server (di Questo Mac il terminale e i file).
  - `start_investigation` compila il dialogo **Nuova indagine**.
- **Le [indagini](#nuova-indagine)** dei server: le cerca e le legge (`investigation_list`, `investigation_get`); su un'indagine a cui lavori scrive le scoperte nella storia (`investigation_note`) e la chiude con l'esito (`investigation_close`), indicandola per id. «Con Skipper, chiudi l'indagine sugli ordini fermi di cliente-uno: era il lock in Redis».
- **Le [Note](0937-note.md)**: le cerca e le legge, ne crea di nuove o aggiunge in fondo a una nota («segnami di ricontrollare i backup di cliente-uno lunedì alle 9»), senza mai cancellare niente.
- Le [Ore lavorate](0939-ore-lavorate.md#da-claude-code): «proponimi le ore di oggi da registrare in Tracker».
- Le [Notizie](09375-notizie.md#con-l-assistente-claude-code-e-le-dashboard) delle categorie che segui (`news_read`, `news_categories`): «con Skipper, riassumimi le notizie di Finanza e mercati di oggi».
- **Vedere cosa hai aperto**, solo se attivi **Vede cosa hai aperto** (spento di serie). Claude Code legge cosa hai in primo piano in Skipper e cosa è aperto (`current_context`), le ultime righe dei terminali aperti in Skipper (`terminals_list`, `terminal_read`, fino a 500 righe) e i [Testi](093-questo-mac.md), anche con le modifiche non salvate (`texts_list`, `text_read`), e le porte aperte nella [Seriale](0957-seriale.md) (`serial_list`, `serial_read`). Così puoi chiedere «cosa dice l'errore nel terminale di cliente-uno?» o «sistemami la query che ho nei Testi» senza copiare niente. Password, email, telefoni, codici fiscali e IBAN arrivano mascherati. Serve che la finestra di Skipper sia aperta (anche dietro le altre). Le sessioni di Claude Code già aperte vedono questi strumenti dopo un riavvio.
- **Proporre modifiche**, solo se attivi **Propone modifiche** (spento di serie). Sono le stesse [modifiche proposte](#modifiche-proposte) degli agenti:
  - `propose_sql`: INSERT, UPDATE e DELETE con WHERE;
  - `propose_redis`;
  - `propose_file`: i file dell'applicazione;
  - `propose_api`: richieste che scrivono.
  - `propose_nodered`: modifiche ai flussi di una risorsa [Node-RED](1021-node-red.md#agenti-e-claude-code), pubblicate con il deploy dopo l'approvazione;
  - `nodered_inject`: avvia un nodo inject di Node-RED, per provare un flusso;
  - `propose_nodered_module`: installa o aggiorna un modulo della palette di Node-RED;
  - `nodered_test_save`, `nodered_test_delete`, `nodered_test_run`: scrivono, tolgono ed eseguono i [test dei flussi](1021-node-red.md#test-dei-flussi). Eseguire chiede l'approvazione, tranne su un Node-RED di prova.
  - `nodered_copy_flow`: [copia un flusso su un Node-RED di prova](1021-node-red.md#copia-su-un-node-red-di-prova), senza approvazione perché la destinazione è di prova.
  - `serial_send`: byte da inviare su una porta della [Seriale](0957-seriale.md#claude-code-e-la-seriale), mostrati anche in esadecimale.
  - `propose_tunnel` e `propose_resource`: [nuovi tunnel](0955-tunnel.md#da-claude-code) e nuove risorse di un server (database, Redis, MQTT, schermo VNC, desktop remoto, Node-RED), su qualsiasi server salvato, anche senza l'accesso degli agenti. Nel dialogo scrivi tu l'eventuale password della risorsa: Claude Code non la vede. Solo aggiunte: cambiare o togliere resta nei form di Skipper.

  Ognuna compare in Skipper con l'anteprima e il motivo, e parte solo se la approvi. Claude Code aspetta la tua risposta fino a 10 minuti. Niente shell: i comandi te li passa con `type_command`. Spegnendo l'accesso o rigenerando il token, le proposte in attesa decadono.
- **Usare le [procedure](0925-procedure.md#con-claude-code-del-mac)**, solo se attivi **Procedure** (spento di serie, indipendente da **Propone modifiche**). È come **Usa Claude Code del Mac**, ma dal Claude Code dei tuoi progetti e su qualsiasi server con l'accesso degli agenti. Per esempio: «con Skipper, crea su cliente-uno gli utenti di questo Excel».

  Claude Code fa quattro passi:
  1. legge le procedure del repository (`procedure_list`);
  2. legge i valori ammessi sul server (`procedure_describe`);
  3. controlla i dati a vuoto (`procedure_check`);
  4. ti manda il **lotto** (`procedure_submit`).

  Le esecuzioni partono solo con **Approva ed esegui** nel pannello delle procedure di Skipper. Le password le genera Skipper e i messaggi per il cliente restano in **Messaggi da inviare**: Claude Code riceve solo l'esito.

Su Questo Mac Claude Code ha già i suoi strumenti (comandi e file): Skipper serve solo a passarti un comando nel terminale di Skipper, per esempio uno con `sudo` o da lanciare tu.

### Sessioni di Claude Code

Il plugin avvisa Skipper di cosa fanno le sessioni di Claude Code di questo Mac: quando si aprono, quando lavorano a una richiesta, quando aspettano un permesso e quando hanno finito. Vale per ogni sessione, nel Terminale di Skipper, in iTerm, in VS Code o dentro tmux. Viaggiano solo la cartella, il branch, il titolo della sessione (o l'inizio della prima richiesta) e l'ultimo messaggio accorciato, con le password mascherate; niente resta salvato.

- Nella [Home](01-introduzione.md#home) la sezione **Claude Code** elenca le sessioni, con in cima quelle che aspettano un permesso.
- Nella barra dei menu il [widget Claude](14-impostazioni.md#il-widget-claude) scrive **2 ATTESA** al posto di CLAUDE finché due sessioni aspettano un permesso.

Gli avvisi arrivano solo con Skipper aperto e l'accesso attivo. Se Skipper è chiuso, Claude Code lavora come sempre: il plugin non fa niente.

### Controllo dei comandi di produzione

Con il plugin installato e **Controllo dei comandi di produzione** attivo (acceso di serie, in Impostazioni → Accesso da Claude Code), ogni comando che Claude Code sta per lanciare sul Mac passa prima da Skipper. Se raggiunge un **server di produzione** di Skipper con `ssh`, `scp`, `rsync` o `sftp`, per esempio `ssh deploy@cliente-uno 'php artisan migrate'`, il comando si ferma e in Skipper si apre **Claude Code vuole lanciare un comando**, con il comando e la cartella della sessione:

- **Consenti**: il comando parte, senza un'altra domanda nel terminale di Claude Code;
- **Rifiuta**, se vuoi con il motivo: il comando non parte e Claude Code legge il perché;
- **Rispondi…**: una domanda o una precisazione in una piccola finestra. Il comando non parte, ma per Claude Code non è un rifiuto. Legge il messaggio, ti risponde nel suo terminale e, se ha ancora senso, rilancia il comando, magari corretto;
- senza risposta per 9 minuti, Claude Code lo chiede nel suo terminale come al solito.

Il server si riconosce dall'host SSH, dal peer NetBird o dal nome del server in Skipper, anche dietro un alias di `~/.ssh/config` (Skipper lo legge con `ssh -G`, senza collegarsi). Il comando viene riconosciuto anche dentro `&&`, `|`, `$(…)`, `if`/`for` e `bash -c '…'`, e dietro `sudo`, `timeout`, `sshpass` o `xargs`. Consentito, rifiutato o senza risposta, il comando va nel [registro produzione](12-sicurezza.md#registro-produzione) come «Claude Code (Mac)». I comandi verso server non di produzione non chiedono niente a Skipper.

Le risposte di Skipper al plugin sono firmate con una chiave che il plugin riceve con **Aggiungi a Claude Code** e che non passa mai in rete: se sulla porta di Skipper rispondesse un altro programma, il plugin ignora la risposta. Quando Skipper è chiuso, non risponde o la risposta non è firmata, un comando che nomina un server di produzione (nome, host SSH o peer NetBird) chiede conferma nel terminale di Claude Code; gli altri vanno avanti come senza plugin.

> [!WARNING]
> È una rete di sicurezza, non una barriera. Un host scritto in una variabile (`ssh $HOST`), dentro uno script o in un alias non riconoscibile non viene visto, e con Skipper chiuso gli alias di `~/.ssh/config` non vengono riconosciuti.

Sicurezza:

- funziona **solo mentre Skipper è aperto** e solo da questo Mac: la porta non è raggiungibile da altri computer;
- serve il **token** che Skipper tiene nella cassaforte delle password. Il plugin lo salva tra i dati protetti di Claude Code. Il comando alternativo invece lo scrive nella configurazione di Claude Code (`~/.claude.json`), quindi **non condividere** il comando;
- le richieste da un browser (con l'header `Origin`, o indirizzate a un nome diverso da `127.0.0.1`/`localhost`) vengono rifiutate, così una pagina web non può usarlo;
- **Rigenera** crea un token nuovo e quello vecchio smette subito di funzionare. Il plugin riceve il token nuovo; con il comando, Claude Code va registrato di nuovo. Spegnendo l'impostazione la porta si chiude.

## Cosa può fare l'agente

| Strumento | Cosa fa |
|---|---|
| `resources` | l'elenco delle risorse disponibili |
| `db_schema` | tabelle di un database; colonne, indici e chiavi esterne di una tabella |
| `db_query` | **una** query di lettura (SELECT, WITH, SHOW, DESCRIBE, EXPLAIN), al massimo 1000 righe, interrotta dopo 30 secondi |
| `db_search` | cerca un valore in tutte le colonne di testo di tutte le tabelle |
| `laravel_failed_jobs` | gli ultimi job falliti con eccezione e payload |
| `redis_scan`, `redis_get`, `redis_info` | chiavi per pattern (SCAN), valore di una chiave, INFO |
| `laravel_queues` | le code Laravel in Redis: in attesa, ritardati, riservati |
| `mqtt_retained`, `mqtt_listen` | gli ultimi valori di un ramo di topic; i messaggi per qualche secondo |
| `influx_schema`, `influx_query` | bucket, measurement, campi e tag; una query Flux di lettura |
| `nodered_flows`, `nodered_flow`, `nodered_nodes` | i flussi di [Node-RED](1021-node-red.md#agenti-e-claude-code), i nodi di un flusso, i moduli installati con l'ultima versione e i tipi di nodo |
| `nodered_debug`, `nodered_context` | cosa fanno i flussi di Node-RED: messaggi dei nodi debug, errori e stato dei nodi, log di Node-RED; le variabili di contesto |
| `nodered_tests` | i test dei flussi di [Node-RED](1021-node-red.md#test-dei-flussi) salvati in Skipper, con l'ultimo esito |
| `nodered_node_help`, `nodered_check` | la documentazione di un tipo di nodo di Node-RED (aiuto, proprietà, uscite, nodi di configurazione); il controllo di una modifica prima di proporla |
| `api_requests`, `api_call` | le [richieste API](094-api.md#agenti) salvate per il server; l'invio di quelle GET, HEAD e OPTIONS |
| `db_explain` | il piano di esecuzione di una query di lettura (MySQL, PostgreSQL, SQLite), anche con ANALYZE |
| `host_status` | lo stato del server: carico, memoria, dischi, servizi systemd (prima quelli in errore), certificati HTTPS e l'ultimo esito del monitoraggio |
| `laravel_errors` | gli errori del log Laravel degli ultimi giorni **raggruppati** per eccezione e messaggio, con quante volte, prima e ultima, dove |
| `logs_search`, `logs_tail` | cerca un testo nei log (Laravel, Caddy, nginx, un servizio con journalctl), anche nei file ruotati e compressi; le ultime righe. Le richieste di Caddy arrivano senza header |
| `web_stats` | dall'access log del web server (Caddy, o nginx se Caddy non c'è): siti, risposte per classe, percorsi con errori 5xx, i più richiesti e i più lenti |
| `docker_status` | sui server con [Docker](095-docker.md): i container con progetto, immagine, stato, health, porte, riavvii, codice d'uscita, lo spazio occupato e i problemi che il monitoraggio segnala; mai le variabili d'ambiente |
| `docker_logs` | le ultime righe del log di un container, anche da un certo momento (`since`) o solo quelle che contengono un testo, con password e dati personali mascherati |
| `git_log` | gli ultimi commit dell'app (cosa è stato rilasciato e quando), anche per un file |
| `health_history` | la storia del [monitoraggio](11-multi-cliente.md#monitoraggio-e-notifiche) del server e delle risorse: quando un problema è cominciato |
| `investigation_note` | scrive una scoperta nella storia dell'[indagine](#nuova-indagine) su cui lavora |
| `investigation_close` | chiude l'indagine su cui lavora con l'esito (causa, prove, correzioni) e, in `reply`, la bozza di risposta al cliente nella formalità del brief |
| `investigation_list`, `investigation_get` | le indagini del server, anche dei colleghi: per trovare casi simili o l'indagine da riprendere |
| `investigation_search`, `investigation_read` | le indagini di tutti i server, mascherate: casi simili già risolti presso altri clienti |
| `helpdesk_requests` | le richieste di assistenza dell'ultimo anno (titolo, riassunto, testo mascherato, stato, server) |
| `investigation_resume` | collega la sessione a un'indagine già in Skipper (la riapre se era chiusa) |

Gli strumenti delle indagini scrivono solo in Skipper, mai sul server.

Nei log e nei commit Skipper **maschera** password, token, e-mail, telefoni, codici fiscali e IBAN prima di passarli all'agente.

Nient'altro in lettura: **niente scritture** fuori dalle [modifiche proposte](#modifiche-proposte). Le query che modificano (`UPDATE`, `DELETE`, `INSERT`, `DROP`, più istruzioni insieme, `SELECT … FOR UPDATE`, `INTO OUTFILE`, `SLEEP`…) vengono rifiutate, e su MySQL e Postgres la query gira comunque in una **transazione di sola lettura**, annullata alla fine. Per MQTT l'agente usa un suo client temporaneo: non pubblica e non tocca le tue sottoscrizioni. Se per sistemare un problema serve una modifica, l'agente la **propone** e decidi tu (vedi sotto).

## Modifiche proposte

Quando per sistemare un problema serve cambiare dei dati o del codice, l'agente **non scrive**: propone la modifica con `propose_sql` (INSERT, UPDATE, DELETE), `propose_redis` (per esempio `DEL` di un lock rimasto appeso, `EXPIRE`, `HSET`), `propose_file` (i [file dell'app](#file-dell-app)) o `propose_api` (una [richiesta API](094-api.md#agenti) salvata con POST, PUT, PATCH o DELETE) o `propose_nodered` (i flussi di [Node-RED](1021-node-red.md#agenti-e-claude-code)) e spiega **perché**. Ovunque tu sia in Skipper si apre la finestra della proposta (con una notifica se Skipper non è in primo piano):

![Una modifica proposta dall'agente: il motivo, l'SQL, la riga che tocca adesso](img/agenti-modifica.jpg)

- **Perché**: la spiegazione dell'agente.
- **SQL**: le istruzioni, **modificabili** prima di approvare (con «ripristina» per tornare a quelle dell'agente). Le istruzioni rischiose sono evidenziate.
- **Cosa tocca adesso**: per ogni UPDATE o DELETE su una tabella, quante righe tocca e quali sono (le prime 20), lette con una SELECT: **prima di approvare non viene scritto nulla**, nemmeno in una transazione annullata. Per Redis, tipo, scadenza e valore attuale di ogni chiave.
- **Approva** (sui server di produzione **Applica su PRODUZIONE**): le istruzioni girano in **una transazione**, tutte o nessuna; l'agente riceve quante righe ha cambiato ogni istruzione. Se hai corretto l'SQL, viene ricontrollato e l'agente vede la versione eseguita.
- **Rifiuta…**: puoi scrivere il motivo, che l'agente legge per proporre altro.
- **Rispondi…**: una domanda o una precisazione, senza approvare né rifiutare («perché anche vendor?», «usa la release corrente»). La finestra si chiude e non viene applicato nulla, ma l'agente sa che non è un rifiuto: ti risponde e, se serve, ripropone, anche modificato. Funziona così perché l'agente aspetta la tua decisione dentro la sua richiesta, e la risposta è l'unico modo per fargli arrivare qualcosa.

La proposta aspetta **10 minuti** (il conto alla rovescia è in alto): poi l'agente riceve «nessuna risposta» e non viene applicato nulla. Interrompendo l'accesso, le proposte in attesa decadono. Se ne arrivano più d'una, si vedono una dopo l'altra.

Non si possono proporre UPDATE o DELETE **senza WHERE**, né DROP, ALTER, TRUNCATE, CREATE, permessi o procedure; su Redis niente FLUSH, CONFIG, EVAL, RENAME e simili. Le proposte valgono per tutti i server, anche di staging, e sui server di produzione proposte, approvazioni e rifiuti vanno nel [Registro produzione](12-sicurezza.md#registro-produzione) con il motivo dell'agente.

### File dell'app

Quando la correzione è nel codice (un controller PHP, un componente `.vue`, una vista Blade, un file di configurazione), l'agente propone le modifiche a Skipper con `propose_file`, anche più file insieme. La finestra mostra, file per file, le **differenze riga per riga** con i colori del linguaggio: in rosso le righe tolte, in verde quelle nuove.

![Una modifica a un file proposta dall'agente: il motivo e le differenze](img/agenti-file.jpg)

- Il testo è **modificabile**: puoi correggere la proposta prima di approvarla, o annullare un singolo blocco con **↶ Annulla modifica**. **ripristina** torna alla proposta dell'agente. Se correggi, l'agente riceve la differenza tra la sua proposta e quanto è stato scritto.
- **Applica su PRODUZIONE** (o **Approva**): Skipper salva una **copia** dei file com'erano in `~/.cache/skipper/backup/` sul server (leggibile solo dal tuo utente; fino alla versione 1.29 la cartella era `~/.cache/connector/` e le copie fatte prima restano lì), poi li scrive **tutti o nessuno**, mantenendo proprietario, gruppo e permessi. Se nel frattempo un file è cambiato (un deploy, un collega), non scrive nulla e te lo dice.
- I file si propongono solo **dentro la cartella dell'app** (il percorso dell'app del server, anche con Deployer: `current` → `releases/N`). Non si possono proporre i file con password e token, né `vendor/`, `node_modules/`, `storage/`, `bootstrap/cache/` e `.git/`.

Cosa serve dopo (`npm run build` per i `.vue`, `php artisan view:clear`, `queue:restart`) l'agente lo chiede come comando della shell, che confermi nel suo terminale (vedi [Permessi dell'agente](#permessi-dell-agente)).

Per la sicurezza Skipper avvia gli agenti **senza la possibilità di modificare i file da soli**: OpenCode e Claude Code senza i loro strumenti di modifica, Codex con la sandbox in sola lettura. L'unica strada per cambiare un file è la proposta, oppure un comando della shell che approvi tu nel terminale dell'agente. Anche questi cambi compaiono in [File cambiati](#file-cambiati).

## File cambiati

**File cambiati** nella striscia viola elenca i file dell'app cambiati da quando l'agente è partito, con le differenze rispetto a com'erano:

![I file cambiati durante la sessione: approvati in Skipper (viola) o cambiati in altro modo (ambra)](img/agenti-file-cambiati.jpg)

- **viola**: scritti da Skipper dopo la tua approvazione;
- **ambra**: cambiati **fuori da Skipper**, per esempio da un comando della shell che hai approvato nel terminale dell'agente, o da un'altra persona. Il pulsante diventa ambra quando ce n'è almeno uno.

Per vedere anche questi ultimi serve che la cartella dell'app sia un repository **git**: all'avvio Skipper annota quali file erano già modificati, e mostra solo quelli cambiati dopo. Senza git compaiono solo i file approvati in Skipper.

**Annulla** riporta un file com'era all'avvio dell'agente (un file nuovo viene cancellato), dopo una conferma. Un file che era già modificato prima della sessione si confronta con l'ultimo commit e non si annulla da qui: Skipper non sa com'era. Sui server di produzione anche gli annullamenti vanno nel registro.

## Password e token nei file

L'agente gira sul server con **l'utente SSH**, lo stesso dell'app: può quindi leggere tutto quello che legge l'app, compresi i file con password e token. Per evitarlo Skipper, all'avvio, riconosce il tipo di progetto (Laravel, Node/Vue, Deployer) e dà all'agente queste regole:

- non leggere i file con segreti: `.env*` (tranne `.env.example`), `auth.json`, `.npmrc`, `.git-credentials`, `.my.cnf`, `.pgpass`, chiavi (`*.pem`, `*.key`, `id_rsa`), `~/.ssh`, `~/.aws`; per Laravel anche `bootstrap/cache/config.php` (dopo `config:cache` contiene tutte le password) e le chiavi in `storage/`; per Deployer `deploy.php`, `hosts.yml` e `shared/.env`;
- non usare i comandi che stampano le credenziali: `env`, `printenv`, `php artisan tinker`, `config:show`, `/proc/*/environ`;
- le stesse regole valgono per i file proponibili con `propose_file`.

> [!WARNING]
> Sono **regole dell'agente**, non del sistema: evitano gli incidenti, ma non sono una garanzia. Con **OpenCode 2** e **Claude Code** sono permessi veri (lettura dei file e comandi negati); **OpenCode 1** nega i comandi ma non ha divieti di lettura per file, e **Codex** non ne ha affatto: lì valgono come istruzioni. Per la garanzia serve un utente dedicato, vedi sotto.

## Dati personali

I dati che l'agente legge vanno al fornitore del modello (OpenAI, Anthropic…). Per questo, in ogni risorsa, **Maschera i dati personali** (attivo di serie) sostituisce prima di inviarli:

- le colonne e i campi JSON dal nome come email, telefono, cellulare, codice fiscale, IBAN, indirizzo: `mario.rossi@example.it` diventa `m•••@e•••.it`, un telefono `+••• ••• ••12`;
- gli indirizzi email dentro i testi (eccezioni, payload dei job, messaggi MQTT);
- **sempre**, anche con il mascheramento spento: password, token, segreti.

In **Altre colonne da mascherare** aggiungi quelle che il nome non rivela, come `nome`, `cognome` o `clienti.ragione_sociale` (solo in quella tabella).

> [!WARNING]
> Il mascheramento guarda i **nomi** delle colonne: una query come `SELECT email AS x` lo aggira. Evita errori, non ferma un agente che vuole aggirarlo. Le vere protezioni sono quelle qui sotto.

## Rendere davvero «sola lettura»

L'agente ha una shell sul server e può leggere il `.env` dell'app, con le credenziali complete: con `mysql` o `redis-cli` potrebbe scrivere senza passare da Skipper. I limiti di Skipper valgono per i suoi strumenti; per una sola lettura vera:

- **Credenziali di sola lettura** nelle risorse di Skipper e, se vuoi, un utente apposta per l'agente:
  - MySQL: `CREATE USER 'agente'@'localhost' IDENTIFIED BY '…'; GRANT SELECT, SHOW VIEW ON sinlog.* TO 'agente'@'localhost';`
  - Redis 6+: `ACL SETUSER agente on >password ~* +@read -@dangerous`
  - InfluxDB: un token con solo **Read** sui bucket (vedi [InfluxDB](102-influxdb.md#aggiungere-influxdb)).
  - MQTT: nell'ACL del broker, per l'utente solo `topic read #`.
- **Un utente Unix dedicato** all'agente, che legge il codice ma non i file con i segreti e non può scrivere nella cartella dell'app: è l'unico modo per garantire che l'agente non veda le password. In una prossima versione Skipper lo preparerà da sé (con `sudo -u agente`). Per ora, a mano: crea l'utente, dagli lettura sul codice (gruppo o permessi `o+r`), togli la lettura a `.env`, `bootstrap/cache/config.php` e simili (`chmod 640`, gruppo dell'app), e avvia l'agente con `sudo -u agente -H` dalla cartella dell'app. L'agente userà una sua chiave del modello in `~agente`.

### Permessi dell'agente

Skipper avvia gli agenti già con questi permessi, solo per quella sessione e **senza toccare** i loro file di configurazione:

- **OpenCode**: niente strumenti di modifica dei file (le modifiche passano da `propose_file`); i comandi della shell **chiedono conferma**, tranne quelli di sola lettura (`ls`, `cat`, `grep`, `tail`, `git status`, `git diff`, `git log`, `php artisan route:list`…; con OpenCode 1 chiedono conferma anche `cat`, `grep`, `tail` e simili); lettura e comandi sui file con segreti **negati**. La configurazione sta in un file di sessione in `~/.cache/skipper/`, cancellato alla fine come il token.
- **Claude Code**: avviato con una configurazione MCP e delle impostazioni solo per quella sessione (`--strict-mcp-config --mcp-config`, `--settings`, file 600 in `~/.cache/skipper/` cancellati alla fine), senza toccare `~/.claude`. Gli strumenti di modifica dei file sono tolti (`--disallowedTools Edit Write NotebookEdit`); gli strumenti di Skipper non chiedono conferma (le modifiche hanno già la finestra di Skipper); la lettura dei file con segreti e i comandi che stampano le credenziali sono **negati**, anche quando passano dalla shell (`cat .env`). I comandi di sola lettura partono subito, gli altri chiedono conferma come di consueto. Gli altri server MCP che hai configurato in Claude Code non vengono caricati in quella sessione.
- **Codex**: `sandbox_mode = "read-only"` e `approval_policy = "on-request"`: legge e lancia comandi di lettura, mentre per scrivere (modifiche ai file, comandi che scrivono) chiede conferma nel terminale. La sandbox di Codex blocca le scritture, non le letture.

Quando l'agente chiede di eseguire un comando, leggilo prima di confermare: un comando che scrive (`sed -i`, `>`, `git checkout`, `npm run build`) cambia il server senza passare dalla finestra di Skipper. I file cambiati così compaiono comunque in [File cambiati](#file-cambiati).

### Utente dedicato

Di solito l'agente gira come l'utente SSH, e quindi può leggere tutto quello che legge lui. Per limitarlo davvero, nel server (Modifica server, sotto «Accesso degli agenti») indica **Avvia gli agenti come l'utente**, per esempio `agente`. Skipper allora:

- scrive i file della sessione (token, configurazione, brief delle indagini) nella home di quell'utente;
- cerca OpenCode, Codex e Claude Code fra i programmi di quell'utente (menu **Agente**, con versione e Aggiorna/Installa);
- avvia l'agente con `sudo -n -H -u agente sh -c '…'`: il comando scritto nel terminale lo mostra.

Sul server serve una volta sola (come amministratore):

```sh
sudo useradd -m -s /bin/bash agente
echo 'deploy ALL=(agente) NOPASSWD: ALL' | sudo tee /etc/sudoers.d/connector-agente
sudo chmod 440 /etc/sudoers.d/connector-agente && sudo visudo -c
# lettura dell'app, ma non del .env
sudo setfacl -R -m u:agente:rX /var/www/sinlog && sudo setfacl -m u:agente:--- /var/www/sinlog/.env
```

Poi installa gli agenti per quell'utente (`sudo -u agente -i`, poi il comando di installazione). La regola permette all'utente SSH di diventare `agente`, non root: con l'utente dedicato i file con password restano illeggibili anche dalla shell dell'agente, invece di dipendere dalle sue regole. Se manca la regola, Skipper lo dice con il comando da aggiungere. Le modifiche ai file proposte e approvate le scrive comunque Skipper, come l'utente SSH.

## Claude Code del Mac

Con l'accesso degli agenti attivo, **Claude Code del Mac** (menu **Agente** del Terminale o Nuova indagine) apre un terminale in **Questo Mac** con Claude Code già collegato a Skipper:

- parte in una cartella vuota creata apposta, con una configurazione MCP e impostazioni solo per quella sessione, cancellate alla fine; `~/.claude` non viene toccato;
- **non ha shell né accesso ai file del Mac**: dei suoi strumenti resta solo la ricerca sul web (`--tools WebSearch`);
- raggiunge il server **solo** con lo strumento `shell_exec` di Skipper, che esegue il comando sulla connessione SSH di Skipper, senza terminale interattivo e con un limite di tempo (2 minuti di solito, al massimo 280 secondi);
- ha anche gli strumenti di sempre: database, Redis, code, API e le modifiche proposte.

> **Attenzione ai comandi con `!`.** Se nel prompt di Claude Code scrivi `! comando`, il comando gira **sul Mac**, non sul server, e non passa da Skipper. Per il server chiedi all'agente di lanciarlo («esegui `sudo -n systemctl status nginx`»): lo farà con `shell_exec`. Ogni risultato di `shell_exec` comincia con lo stato attuale di sudo senza password, così l'agente non deve indovinarlo.

Come vengono trattati i comandi:

- **Letture semplici**, cioè senza `|`, `;`, `>`, `$( )` né sudo, come `ls`, `cat`, `tail`, `grep`, `df`, `ps`, `systemctl status`, `journalctl -n` e `git log`: partono subito.
- **Tutti gli altri** (sudo, pipe, scritture, riavvii) aprono una finestra con il motivo dell'agente e il comando **modificabile**, colorato: `sudo` in rosso, pipe e redirezioni in ambra, opzioni in blu, testi tra virgolette in verde. Un'etichetta dice come Skipper lo classifica (**Lettura**, **Modifica**, **Pericoloso**); se lo cambi, sotto resta barrato quello proposto dall'agente. Puoi **Eseguire** il comando, **Rifiutarlo** (l'agente legge il motivo), **Rispondere** con una domanda o una precisazione (il comando non parte, l'agente risponde e lo ripropone se serve) o lasciarlo scadere dopo 10 minuti.
  - Nella finestra puoi anche scegliere **Approva anche i prossimi comandi** per qualche minuto (al massimo quanto dicono le Impostazioni, 30 minuti di solito).
  - Restano fuori dall'approvazione automatica, e chiedono ogni volta, i comandi che possono lanciare qualunque programma: redirezioni (`>`), sostituzioni (`$( )`), più comandi in fila (`;`, `&&`), sudo e su, shell e interpreti (`bash`, `python`, `perl`, `node`, `php -r`, `awk`, `sed`), programmi che ne lanciano altri (`xargs`, `env`, `timeout`, `find -exec`, `docker exec`) e quelli che usano la rete (`curl`, `wget`, `ssh`, `rsync`, `nc`). La finestra lo dice sotto il comando. Una pipe di sole letture, come `ps aux | grep php`, rientra invece nell'approvazione automatica.
- **Comandi pericolosi**: dischi e partizioni, `reboot`/`shutdown`, firewall, SSH, utenti e password, sudoers, `rm -r` di cartelle di sistema, `DROP DATABASE`, la regola o il timer della modalità brave. Anche il codice passato a una shell (`curl … | sh`, `base64 -d | …`), una shell aperta verso la rete (`nc -e`), i privilegi dati a un programma (`chmod +s`, `setcap`) e quello che parte da solo (cron, systemd, `.bashrc`).
  - Chiedono **sempre** conferma, con un avviso in rosso, anche durante l'approvazione automatica, e dopo «Esegui» anche **Touch ID** (o la password del Mac), se attivo nelle Impostazioni. La richiesta la fa Skipper, non la finestra: vale anche se hai modificato il comando rendendolo pericoloso.
  - Lo stesso vale per i comandi che leggono file con segreti o stampano l'ambiente (`.env`, `~/.ssh`, `printenv`).
- L'output torna all'agente con password e chiavi mascherate, tagliato se è troppo lungo.

Ogni comando va nel **registro** (Strumenti → Registro produzione) anche se il server non è di produzione, insieme a chi l'ha approvato, se è stato modificato e il codice di uscita.

## Modalità brave

Per le **emergenze**: permette di dare a [Claude Code del Mac](#claude-code-del-mac) `sudo` **senza password per un tempo limitato**, con l'utente SSH del server. Va attivata a mano, server per server, in **Server → Agenti → Modalità brave** (serve anche l'accesso degli agenti). È una scelta di questo Mac: non viene condivisa con il team. Senza Modalità brave Claude Code del Mac funziona lo stesso, ma senza sudo senza password.

La finestra **Brave**, per accendere sudo senza password, prolungarlo o revocarlo, si apre da più punti:

- il pulsante rosso **Brave** nel **Terminale** del server;
- il tasto destro sul server nella barra laterale, voce **Modalità brave…**;
- il riquadro rosso **Brave** tra gli strumenti della **Panoramica** del server;
- ⌘K, **Modalità brave su …** (il server in primo piano);
- un clic sulla **fiammella rossa** accanto al nome del server, quando sudo è già acceso.

Se la Modalità brave non è abilitata per il server, la voce del tasto destro e quella di ⌘K aprono il modulo del server sulla casella **Modalità brave**, evidenziata.

Con sudo **già acceso da questo Mac**, il tasto destro sul server mostra **Brave attivo fino alle …** con un sottomenu: **Revoca ora**, **+15 min**, **+30 min**, **Avvia Claude Code del Mac**, **Rapporto d'intervento…** e **Apri la finestra Brave…**. Se l'ha acceso un collega, il menu dice chi e fino a quando.

Claude Code del Mac si avvia dal pulsante **Avvia Claude Code del Mac** della finestra Brave, quando sudo è attivo, oppure dal menu **Agente** del Terminale.

### sudo senza password

Si attiva nella stessa finestra:

- scrivi il **motivo**, scegli la **durata** (da 15 minuti a 4 ore, o fino al massimo delle Impostazioni) e scrivi il nome del server per conferma;
- scegli **cosa permette sudo**:
  - **Tutto**: qualsiasi comando come root;
  - **Solo servizi**: solo i comandi dell'elenco delle Impostazioni (di solito `systemctl`, `journalctl`, `service`, `nginx`, `supervisorctl`, `php-fpm`). Gli altri comandi con sudo chiedono la password e falliscono, e l'agente lo sa. Riduce gli errori ma **non è una barriera**: con `systemctl edit` o un pager si può comunque diventare root;
- poi inserisci la **password sudo** dell'utente SSH: serve una volta sola e qui **non viene salvata**. Con l'occhio a destra del campo la vedi prima di confermare (lo stesso occhio c'è in ogni finestra che chiede una password). Se però l'hai salvata con **Ricorda** dalle [azioni sui servizi](09-server-e-code.md#azioni-sui-servizi), il campo non c'è e basta **Touch ID** (chiesto sempre in questo caso);
- se in Impostazioni è attiva **Conferma con Touch ID** (lo è di solito), il Mac chiede anche Touch ID o la sua password.

Con un unico `sudo`, Skipper:

1. prepara il file `/etc/sudoers.d/90-connector-brave`, con chi l'ha acceso, quando, il motivo e la scadenza:
   ```
   # connector-brave-until=2026-11-09T11:00:00Z
   # acceso da: … il …
   # motivo: …
   Defaults:deploy !requiretty
   Defaults:deploy !authenticate
   Defaults:deploy log_output
   deploy ALL=(ALL:ALL) NOTAFTER=20261109110000Z NOPASSWD: ALL
   ```
   Nell'esempio l'utente SSH è `deploy`. In sudoers vale l'ultima regola che corrisponde: se in fondo a `/etc/sudoers`, dopo `@includedir /etc/sudoers.d`, c'è una regola che concede tutto all'utente con password (come `deploy ALL=(ALL:ALL) ALL`), letta dopo riporterebbe la password. Con **Tutto** la riga `Defaults:deploy !authenticate` vale comunque, in qualsiasi punto si trovi l'altra regola; sparisce con il file, alla scadenza o con la revoca. Con **Solo servizi** non c'è (varrebbe per tutti i comandi), quindi quella riga in fondo la annulla: vedi [Se qualcosa non va](#se-qualcosa-non-va);
2. lo controlla con `visudo -cf` e lo installa con permessi `0440`. Se il `sudo` del server non conosce `NOTAFTER` o `log_output`, usa una regola più semplice e te lo segnala;
3. fa partire **sul server** un timer che lo cancella alla scadenza: systemd, altrimenti `at`, altrimenti un processo in attesa. Così la regola sparisce anche se il Mac si spegne o perde la rete. Ogni attivazione e ogni prolunga scrivono nel file un codice diverso (`connector-brave-gen`), e il timer cancella il file solo se ha ancora il suo codice: un timer vecchio non può togliere una regola prolungata;
4. controlla che `sudo -n` ora funzioni. Se un'altra regola di sudoers lo impedisce, **toglie subito** il file e il timer (con la stessa password) e ti dice quale riga di `/etc/sudoers` lo annulla.

**Prolungare.** Con **+15 min** o **+30 min** (nella finestra Brave) e **+15** (nella barra rossa) la scadenza si sposta senza ridigitare la password, fino al massimo in tutto delle Impostazioni (4 ore di solito). Con **Solo servizi** sudo non può riscrivere la regola da solo, quindi la password serve di nuovo. Anche qui, se attiva, la conferma con Touch ID.

La regola si toglie:

- alla **scadenza**;
- con **Revoca ora**, nella finestra o nella barra rossa;
- quando chiudi la scheda del terminale di Claude Code o premi **Interrompi accesso**, se era l'ultimo Claude Code del Mac su quel server. Uscire da `claude` dentro la scheda non basta: la sessione resta aperta finché non chiudi la scheda, e in tmux la scheda chiusa lascia la sessione aperta;
- quando chiudi Skipper.

Se dopo un riavvio il timer si è perso, `NOTAFTER` blocca comunque `sudo` dopo la scadenza (con **Tutto**, però, la riga `!authenticate` resta valida finché c'è il file: in quel caso la scadenza dipende dal controllo qui sotto). Il file rimasto viene cancellato la prossima volta che apri il Terminale del server. Lo stesso controllo riconosce una regola **accesa da un altro Mac** (un collega) o da prima di riavviare Skipper: compare la barra rossa e la puoi revocare. Prima di avviare un agente sul server, Skipper controlla sempre se la regola c'è. Con `log_output` sudo registra anche l'output di ogni comando in `/var/log/sudo-io`, utile per mostrare al cliente cosa è stato fatto.

Mentre è attivo:

- in basso a destra c'è una **barra rossa** con il tempo che resta, **+15** e **Revoca ora**, visibile ovunque tu sia in Skipper. Se copre qualcosa, **trascinala** dove vuoi oppure **riducila** con l'icona a destra: resta una pastiglia con la fiamma e un **anello** che si svuota col passare del tempo (ambra negli ultimi 10 minuti, giallo e lampeggiante negli ultimi 5), che si riapre con un clic. Posizione e riduzione vengono ricordate;
- la fiamma si «accende» quando attivi o prolunghi e la voce si spegne in grigio quando la regola viene tolta;
- i terminali del server e la scheda di Claude Code hanno una **cornice rossa che pulsa** piano e una fiamma nella linguetta (con «Riduci movimento» di macOS la cornice resta ferma);
- nella barra laterale il server ha una **fiamma**: il tooltip dice fino a quando, chi l'ha acceso e perché;
- nella **barra dei menu** del Mac l'icona di Skipper mostra 🔥, e il menu elenca i server con sudo attivo e la voce **Revoca sudo senza password**, che funziona anche con la finestra di Skipper chiusa;
- una notifica avvisa 5 minuti prima della scadenza.

**Il team lo vede.** Se il server è condiviso con il team, Skipper lascia nell'archivio del team un piccolo avviso cifrato (chi, fino a quando, motivo, «tutto» o «solo servizi»), tolto alla revoca o alla scadenza. Ai colleghi, al successivo aggiornamento del team (entro 2 minuti), compaiono la fiamma sul server e, sotto la barra rossa, una voce bianca «acceso da …» con **Apri**, che porta al Terminale del server: lì Skipper riconosce la regola e la si può revocare. Se ti disturba, **riducila** con l'icona a destra: diventa una bolla bianca bordata di rosso con il nome del collega (o quanti sono) e il tempo che manca, accanto alla tua pastiglia se hai una regola accesa; un clic riapre tutto e la scelta viene ricordata. Se il Mac che l'ha acceso si spegne di colpo l'avviso resta fino alla scadenza. Una regola accesa da un collega e riconosciuta dal tuo Skipper si toglie solo con **Revoca ora**: non la revocano la chiusura di Skipper, la fine della tua sessione di Claude Code né «Revoca sudo senza password» della barra dei menu, perché il collega potrebbe starci lavorando. Se la prolunghi tu, il suo Skipper non lo sa e alla vecchia scadenza la mostra spenta.

> [!WARNING]
> Finché la regola esiste, **ogni processo dell'utente SSH è root**, non solo Claude Code: un tuo terminale, un cron, un processo dell'app. Per questo:
>
> - gli agenti avviati **sul server** vengono chiusi all'attivazione e non si possono riaprire, perché la loro shell non passa dalle approvazioni di Skipper;
> - un agente avviato sul server fuori da Skipper non si può fermare.
>
> Anche un comando «senza sudo» può diventare root (`… | sudo tee /etc/…`): con sudo attivo, leggi ogni comando come se girasse da root. Usala solo quando serve davvero, per il tempo minimo, e avvisa il cliente.

Se l'utente ha **già** sudo senza password per altre regole del server, la finestra lo dice: in quel caso la modalità brave non cambia nulla.

### Rapporto d'intervento

Per dire al cliente cosa è stato fatto: **Rapporto d'intervento** accanto all'**Esito** di un'[indagine](#nuova-indagine) (lo propone anche Skipper dopo una revoca). Dal registro di questo Mac raccoglie l'ultimo intervento sul server, cioè dall'ultimo avvio di Claude Code del Mac o dall'ultima attivazione di sudo fino all'ultima voce brave (le chiamate di altri agenti venute dopo restano fuori), oppure le ultime 24 ore o gli ultimi 7 giorni:

- server, periodo e numero di comandi;
- un **riassunto** da mandare al cliente: lo scrive Claude Code a fine lavoro con lo strumento `intervention_summary` (se non l'ha fatto, **Chiedi il riassunto all'agente** copia la frase da incollare nella sua scheda; poi **Ricarica**). Lo puoi correggere nella finestra;
- la **tabella dei comandi**: ora, comando, esito (codice di uscita, oppure rifiutato, scaduto o non confermato con Touch ID) e come è stato approvato;
- la **cronologia**: Claude Code avviato, sudo attivato (con motivo e permessi), prolungato, revocato o scaduto.

**Copia** lo mette negli appunti in Markdown, **Salva .md** lo salva in un file. L'output dei comandi non c'è: sul server lo registra sudo in `/var/log/sudo-io`, dove supportato.

### Interventi nel calendario

Con l'account Google collegato e un **Calendario degli interventi** scelto in [Impostazioni → Google](14-impostazioni.md#google), ogni intervento con sudo senza password acceso da questo Mac diventa un evento quando viene revocato o scade: «🔥 [Server] » seguito dalla prima riga del riassunto dell'agente (o «intervento con sudo senza password»), dall'inizio dell'intervento alla revoca. Nella descrizione ci sono il riassunto, il numero di comandi e il rapporto (tagliato se molto lungo). Utile per le ore da fatturare e per ritrovare cosa è stato fatto. Si spegne con **da solo** nella stessa impostazione. Se Google non risponde l'evento non viene creato, ma revoca e rapporto funzionano come sempre.

### Impostazioni della modalità brave

In **Impostazioni → Modalità brave** (valgono per questo Mac):

- **Conferma con Touch ID**: per i comandi pericolosi, per attivare e per prolungare sudo senza password;
- **Durata proposta** e **Durata massima** (in tutto, prolunghe comprese);
- **Approvazione automatica fino a**: la finestra più lunga di «Approva anche i prossimi comandi»;
- **Sempre pericolosi**: testi che, se compaiono nel comando, chiedono sempre conferma con l'avviso rosso (per esempio `artisan migrate`);
- **Letture in più**: comandi che partono subito quando sono usati da soli, senza sudo, pipe o redirezioni (per esempio `htop`);
- **Comandi di «solo servizi»**: percorsi completi, uno per riga.

## Se qualcosa non va

- **«il server SSH non permette di aprire porte verso Skipper»**: in `/etc/ssh/sshd_config` del server c'è `AllowTcpForwarding no` (o `local`). Serve `AllowTcpForwarding yes` (o `remote`), poi `systemctl reload sshd`.
- **L'agente non vede gli strumenti di Skipper**: guarda la striscia viola. Se dice «in attesa che si colleghi» anche ad agente avviato, l'agente non ha letto la configurazione: va avviato dal comando di Skipper (non da un terminale aperto prima), e le versioni molto vecchie di Codex non supportano i server MCP via HTTP. Se dice «collegato», gli strumenti ci sono: chiedi esplicitamente di usare gli strumenti `connector` (per OpenCode si chiamano `connector_db_query`, `connector_resources`…).
- **OpenCode 2**: di solito lavora con un servizio in background condiviso, avviato una volta e con la sua configurazione; Skipper lo avvia invece con `--standalone`, un server privato per quella sessione che riceve la configurazione di Skipper. Disattiva anche, per i suoi strumenti, la «Code Mode», così il modello li vede direttamente. La versione si legge con `opencode --version`; se Skipper non trova OpenCode nel PATH usa la configurazione della 1.x, che la 2 accetta ma con la Code Mode attiva.
- **L'agente dice di non poter modificare un file**: è voluto. Le modifiche ai file passano da `propose_file`; se l'agente non la usa, chiediglielo esplicitamente («proponi la modifica con propose_file»). Serve il percorso dell'app nelle impostazioni del server.
- **OpenCode chiede conferma per ogni comando**: solo i comandi di lettura più comuni partono senza conferma. Puoi rispondere «sempre» nel terminale di OpenCode per quella sessione.
- **Brave: «password sudo errata»**: è la password dell'utente SSH sul server, non quella del Mac. **«non può usare sudo su questo server»**: l'utente non è tra i sudoers; serve un amministratore del cliente.
- **Brave: «la regola è installata ma sudo chiede ancora la password»**: una regola letta dopo `90-connector-brave` chiede la password per lo stesso utente (vale l'ultima regola che corrisponde). Di solito è una regola come `deploy ALL=(ALL:ALL) ALL` in fondo a `/etc/sudoers`, dopo `@includedir`, e il messaggio la cita. Con **Tutto** non succede più; con **Solo servizi** usa **Tutto**, oppure sposta con `visudo` le righe di quell'utente prima di `@includedir`. Skipper toglie subito la regola inutile; se non può (prolunga senza password), si toglie alla scadenza.
- **Brave: «questo server vuole un terminale per sudo»**: in `/etc/sudoers` c'è `Defaults requiretty` (succede sulle vecchie CentOS e RHEL), e Skipper attiva la regola senza terminale. Toglilo con `visudo`, oppure aggiungi `Defaults:<utente> !requiretty`.
- **Brave: Claude Code dice che sudo chiede la password**: se il comando l'hai scritto tu con `!`, è girato sul Mac (vedi sopra). Con **Solo servizi**, il comando non è nell'elenco: allarga l'elenco nelle Impostazioni e riattiva, oppure usa **Tutto**. Altrimenti il sudo senza password non è attivo o è scaduto: attivalo dalla finestra Brave, se serve davvero.
- **Brave: «conferma con Touch ID non riuscita»**: hai annullato la richiesta del Mac, oppure il Mac non ha né Touch ID né password utilizzabili. Il comando non è stato eseguito. La conferma si disattiva in Impostazioni → Modalità brave.
- **Agente «non trovato»**: Skipper lo cerca nel PATH e nelle cartelle più comuni (`~/.local/bin`, nvm…). Se è altrove, sceglilo comunque: il comando parte nel tuo terminale, con il tuo PATH.
