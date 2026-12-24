# Changelog

Tutte le modifiche rilevanti di Skipper (fino alla 1.26 Connector) sono raccolte qui. Il formato segue [Keep a Changelog](https://keepachangelog.com/it-IT/1.1.0/) e la numerazione il [versionamento semantico](https://semver.org/lang/it/). Le stesse note sono nell'app, in **Guida → Novità**.

## [Non rilasciato]

## [1.53.1] - 2026-12-24

### Aggiunto

- **Avvia agente dal tasto destro sul server**: nella barra laterale, sopra «Modalità brave…», la voce **Avvia agente** apre l'elenco (Claude Code del Mac, OpenCode, Codex e Claude Code sul server, Nuova indagine) senza passare dal Terminale. Se l'accesso degli agenti è spento, apre il modulo del server sulla casella da attivare.

### Modificato

- **PIN nascosto e di almeno 6 cifre in «Nuovo utente»**: il core di SinLog con lo skeleton 3.0 vuole PIN di almeno 6 cifre e non li tiene più in chiaro. Nella procedura il PIN diventa un segreto: nascosto nello storico, nel rapporto e nel registro produzione, e Claude Code non può indicarlo. Skipper controlla il formato prima di partire.
- **Segreti scritti a mano con `pattern` e `max`**: nelle procedure un parametro `password` scritto nel modulo rispetta il formato richiesto, e il messaggio d'errore riporta l'aiuto del campo.

### Corretto

- **Pagina che scivolava verso l'alto con la rotella**: con alcuni mouse, continuando a scorrere a fine corsa, tutta l'interfaccia poteva salire e lasciare una banda scura sotto. Ora scorrono solo i riquadri, mai la finestra intera.

## [1.53.0] - 2026-12-21

### Modificato

- **Token dedicato per le API di provisioning**: le procedure che chiamano l'API di SinLog (Macchina, Pilot e quelle con `[api]` predefinita) usano `AUTH_PROVISIONING_API_TOKEN` del `.env` e, se manca o è vuoto, `AUTH_INTERNAL_API_TOKEN` come prima. Così funzionano sia con i core nuovi, dove il token dedicato sostituisce quello interno, sia con i vecchi.
- **Filtro `or:` nelle procedure**: `{{env.A|or:env.B}}` usa il valore di `env.B` quando `env.A` manca o è vuoto.

## [1.52.2] - 2026-12-17

### Corretto

- **«Update.install called before Update.download»**: con l'aggiornamento già scaricato in sottofondo, la ricerca automatica successiva ne prendeva una copia senza il file scaricato, e «Installa e riavvia» falliva con questo errore. Ora resta quella scaricata e, se il file manca comunque, Skipper lo riscarica e installa.
- **Traccia del riavvio tolta**: la doppia icona nel Dock non si è più vista, quindi `riavvio.log` non serve più. Skipper lo cancella all'avvio.

## [1.52.1] - 2026-12-17

### Corretto

- **Mai due Skipper aperti dopo l'aggiornamento**: dopo «Installa e riavvia» poteva capitare di ritrovarsi con due icone nel Dock, entrambe aperte. Ora Skipper si riapre solo quando la versione vecchia è chiusa davvero, e la chiude lui se resta bloccata. Ogni riavvio lascia una breve traccia in `~/Library/Logs/it.sintattica.connector/riavvio.log`: se le icone tornano due, quel file dice perché. Anche questa correzione vale dal prossimo aggiornamento in poi.

## [1.52.0] - 2026-12-17

### Aggiunto

- **Modalità brave senza aprire il Terminale**: la finestra Brave si apre anche col tasto destro sul server nella barra laterale, dal riquadro **Brave** nella Panoramica, da ⌘K («Modalità brave su …») e con un clic sulla fiammella rossa. Con sudo già acceso, il tasto destro mostra fino a che ora e permette di revocarlo, prolungarlo, avviare Claude Code del Mac o aprire il rapporto d'intervento senza aprire nulla. Dove la modalità non è abilitata, la voce apre il modulo del server sulla casella **Modalità brave**.
- **Avvia Claude Code del Mac dalla finestra Brave**: con sudo attivo, un pulsante lo avvia direttamente, senza passare dal menu Agente del Terminale.

## [1.51.2] - 2026-12-17

### Corretto

- **Una sola icona nel Dock dopo l'aggiornamento**: dopo «Installa e riavvia» (e dopo il ripristino di un backup) Skipper si riapriva in una seconda icona, mentre quella fissata nel Dock restava spenta. Ora si riapre nella sua icona. La correzione vale dal prossimo aggiornamento in poi: quello che la installa può duplicarla ancora una volta.

## [1.51.1] - 2026-12-16

### Corretto

- **Numero rosso delle pagine web con più finestre**: leggendo le notifiche di una pagina in una finestra, il numero rosso restava nelle altre, che contavano anche le notifiche arrivate mentre la pagina era già sotto gli occhi. Ora sparisce ovunque.
- **«Continua con Google» nelle pagine web**: il pulsante di accesso di un sito (per esempio Telescope) apriva il login nel browser, che dopo l'accesso restava su una pagina bianca e la pagina in Skipper non si collegava. Ora il login con Google, Microsoft, Apple o GitHub si apre in una finestrella di Skipper, che si chiude da sola a login fatto. Le password salvate si scelgono dalla chiave 🔑 della pagina, che compila la finestrella, e un login nuovo si può salvare.

## [1.51.0] - 2026-12-15

### Aggiunto

- **Rispondi a un agente senza decidere**: quando Claude Code o un altro agente chiede di eseguire un comando o di applicare una modifica, oltre a Esegui e Rifiuta c'è **Rispondi…**, per una domanda o una precisazione. Non parte niente, ma l'agente sa che non è un rifiuto: ti risponde e, se serve, ripropone. C'è anche nei comandi di Claude Code verso la produzione, nei nuovi tunnel e nelle nuove risorse, negli invii sulla porta seriale, nei lotti di procedure e, nella chat dell'Assistente, quando chiede un server o uno strumento MCP.
- **Affianca in Home e Multitasking**: anche la Home e Multitasking hanno **Affianca** nella barra in alto, e si possono aprire in una linguetta del lato destro (dall'elenco di Affianca, dal tasto destro nella barra laterale o da ⌘K → «Affianca Home», «Affianca Multitasking»). Tornando alla Home la vista affiancata non sparisce più.
- **Multitasking e Prompt in un pannello stretto**: la colonna del progetto si apre sopra il terminale da un pulsante, e nei Prompt la colonna con Intervista e suggerimenti va sotto il testo, così l'editor resta usabile.

## [1.50.1] - 2026-12-14

### Corretto

- **Unisci a…**: la tendina propone per prima la richiesta più probabile (stesso mittente, stesso thread); le indagini vengono dopo.
- **Affiancato nei Markdown e nelle Note**: scorrendo l'anteprima verso il basso, a volte risaliva un po' da sola. Ora testo e anteprima si seguono solo dal pannello che stai usando.
- **Terminale con Git e un file aperti**: con il terminale basso, il pannello Git (e quello dei File) usciva dal suo spazio e si sovrapponeva alla barra dell'editor del file.
- **Modalità brave revocata**: dopo «Revoca ora» (o alla scadenza) restava per qualche minuto la pillola «acceso da» col tuo nome, come se l'avesse acceso un collega, fino alla sincronizzazione successiva del team. Ora sparisce subito.

## [1.50.0] - 2026-12-14

### Aggiunto

- **Pagina Assistenza**: nel menu di sinistra e in ⌘K, una lista sola con tutte le indagini di tutti i server e le richieste di assistenza senza indagine. Si filtra per testo, tipo, stato (con il filtro rapido **in attesa**), cliente, server, periodo e «solo le mie». Un clic apre l'indagine o le azioni della richiesta. Nella Home e nella Panoramica del server, **Tutte…** apre la pagina già filtrata, e accanto alla voce del menu c'è il numero delle richieste in attesa.
- **Richieste di assistenza per un anno**: dopo 30 giorni passano nello storico dell'archivio del team, invece di sparire, e restano leggibili nella pagina Assistenza e dagli agenti fino a un anno.
- **Casi passati per gli agenti**: il brief di ogni nuova indagine elenca i casi simili già chiusi, anche di altri server e clienti. Gli agenti, l'Assistente e Claude Code possono cercare in tutte le indagini (`investigation_search`, `investigation_read`) e nelle richieste di assistenza (`helpdesk_requests`), in sola lettura e con i dati personali mascherati.
- **Indagini: risposta al cliente**. La bozza di risposta non è più dentro l'Esito: ha un suo campo, **Risposta al cliente**, con **Copia** e **Copia e apri in Gmail**, che copia la bozza e apre la conversazione del cliente (o la mail della richiesta di assistenza). Le pillole **Lei · Tu · Voi** scelgono la formalità: l'agente scrive la bozza così, e Skipper ricorda la scelta per cliente. **Rigenera** fa riscrivere la bozza a Claude con la formalità scelta, partendo da segnalazione ed esito; nelle indagini vecchie **Genera la bozza** la ricava dall'esito.
- **Richieste da helpdesk: il «grazie» del cliente non riapre la richiesta**. Quando il cliente risponde a una richiesta risolta, Claude legge la risposta. Un ringraziamento o una conferma la lascia risolta, senza pillola né notifica: nella Home compare «il cliente ha risposto: «…»», con **Rimetti in attesa** se Claude si è sbagliato, e la risposta va nella storia dell'indagine. Una nuova domanda o un problema che resta la rimette in attesa come prima.
- **Unisci a… anche alle indagini**: la tendina propone, oltre alle richieste, le indagini degli ultimi 7 giorni senza una richiesta di assistenza, come quelle prese Da Gmail. La richiesta si collega all'indagine ed è risolta se l'indagine è chiusa. Una risposta del cliente che arriva nel thread Gmail di un'indagine presa Da Gmail nasce già collegata, e un ringraziamento a un'indagine chiusa non fa comparire la pillola.
- **Indagini Da Gmail e richieste di assistenza**: se la mail presa con «Da Gmail» è di una richiesta di assistenza in attesa, l'indagine la prende e la collega, e chiudendo l'indagine la richiesta si segna risolta per tutti, come per quelle avviate con «La prendo io».

### Corretto

- **Richieste da helpdesk riaperte**: per una richiesta che ha già un'indagine, «La prendo io» apriva una indagine nuova; ora riapre la stessa, e la pillola ha **Indagine** al posto di «Unisci a…», che non poteva funzionare.

## [1.49.0] - 2026-12-13

### Aggiunto

- **Prompt nei progetti di Multitasking**: nella linguetta di un progetto, accanto a Terminale tmux e File, **Prompt** aiuta a scrivere i prompt per Claude Code. Mentre scrivi, i **controlli** dicono cosa manca (come verificare il lavoro, i file coinvolti, l'obiettivo in apertura) e segnalano le parole vaghe, i punti che cominciano con «questo» e i divieti senza alternativa. Quando smetti di scrivere, Claude propone **suggerimenti** da aggiungere con un clic, tenendo conto di `CLAUDE.md`, branch e file modificati del progetto. L'**Intervista** ti fa poche domande sulle lacune e mette le risposte nel prompt, sotto «Chiarimenti». Con **@** citi i file del repository. **Invia a Claude Code** incolla il prompt nella sessione tmux del progetto senza premere Invio, solo dopo aver controllato che in primo piano ci sia davvero Claude Code. I prompt sono note di tipo **Prompt**: compaiono in Note e in ⌘K, ma si aprono sempre nel loro progetto.
- **Prompt: Sistema, Analizza, modelli, regole ripetute, definizioni con @**. **Sistema** riordina la bozza in un prompt strutturato (obiettivo in apertura, poi solo le sezioni che servono, le lacune in «Domande aperte») e la mostra come differenze dal tuo testo: tieni la tua versione blocco per blocco e poi **Applica**. **Analizza** elenca fino a otto problemi dal più grave; un clic seleziona il punto nel testo. **Nuovo prompt** può partire da un modello (Bug, Nuova funzione, Modifica o refactoring, Indagine, o uno tuo salvato da **…**), col cursore sul primo punto da completare. Una regola scritta in tre o più prompt del progetto viene proposta per il `CLAUDE.md`, dove Skipper la aggiunge in fondo dopo la tua conferma (il commit resta a te). Con **@** si citano anche funzioni, classi e tipi del repository, con file e riga.
- **Prompt liberi**: la pagina **Prompt**, nel menu di sinistra e in ⌘K, raccoglie i prompt non legati a un progetto, con controlli, suggerimenti di Claude, Intervista, Sistema, Analizza e modelli, anche con Multitasking spento. **Invia a Claude Code** li incolla in un Claude Code aperto nel Terminale di Questo Mac, dopo aver controllato che sia davvero in primo piano (servono il plugin di Accesso da Claude Code); se non ce n'è uno, **Apri Claude Code…** lo apre in una cartella a scelta. Con **… → Aggancia a un progetto** un prompt libero passa nella linguetta di un progetto di Multitasking, e **Rendi libero** lo riporta indietro. **Nuovo** in Note con il filtro Prompt apre la pagina Prompt.

### Modificato

- **Nuova indagine**: la tendina del server ha la ricerca, come quella delle Procedure: scrivi parte del nome, del cliente o di un tag e scegli con le frecce e Invio. «Agenti spenti» resta accanto ai server senza accesso degli agenti.

### Corretto

- **Widget Claude nella barra del Mac**: torna a mostrare l'uso della sessione di 5 ore e della settimana. Claude Code ora scrive anche quanta parte del periodo è passata («1h 57m of 5h», «day 3 of 7») e Skipper non riconosceva più le righe dei limiti.

## [1.48.1] - 2026-12-11

### Modificato

- **Pillole delle richieste da helpdesk**: si riducono a una bolla con il numero delle richieste anche quando sono una o due, con l'icona a destra della prima pillola, come la barra della modalità brave; restano ridotte finché non le riapri con un clic.

## [1.48.0] - 2026-12-11

### Aggiunto

- **Multitasking** (personale, da accendere in Impostazioni → Multitasking): una pagina per lavorare su più progetti in parallelo, con una scheda per ogni progetto che sviluppi, di un cliente o una libreria (anche il core), con il suo **tipo**. Ogni scheda mostra la cartella sul server di sviluppo con branch e file modificati, le sessioni tmux e i Claude Code aperti, al lavoro o fermi, e i server del progetto. Claude Code risulta **al lavoro** anche durante un comando lungo, perché Skipper guarda anche se sta usando il processore. Accanto al nome, le etichette **tmux** e **Claude** dicono subito se il progetto ha una sessione tmux aperta e se dentro c'è Claude Code. Il server di sviluppo si sceglie in Impostazioni → Multitasking. Il clic sulla scheda apre il progetto in una linguetta sua dentro la pagina, e la scheda di un progetto aperto si riconosce dal bordo verde e dall'etichetta **APERTO**: a sinistra le sue sessioni, i suoi server e le note, a destra il suo **Terminale tmux**, i suoi **File** e i suoi **server**, ognuno con tutta la sua pagina (Panoramica, database, File, Terminale, Host, Log…), senza niente degli altri progetti e senza lasciare la pagina. Le linguette restano aperte passando ad altre pagine di Skipper. La ✕ della linguetta chiude terminale e file del progetto e chiede se chiudere anche le sue sessioni tmux. In fondo ci sono le sessioni del server di sviluppo che non sono di nessun progetto. Si cerca per nome, si filtra per tipo o solo i progetti con sessioni aperte, e la stella tiene in cima quelli in corso. Aprendo un progetto, nel suo terminale parte subito **Claude Code** (si spegne in Impostazioni → Multitasking → Apri Claude Code con il progetto): Skipper non scrive niente se Claude Code c'è già o se nella sessione gira altro. Le **sessioni in background** di Claude Code, quelle che restano accese senza terminale, compaiono con il loro nome e si chiudono dalla ✕, come ogni Claude Code fuori da tmux; la conversazione resta. Chi non la accende non vede differenze.

## [1.47.0] - 2026-12-10

### Modificato

- **Aggiornamenti automatici**: Skipper scarica le versioni nuove dalle release del progetto su GitHub, ne controlla la firma e si aggiorna da solo con **Aggiorna e riavvia**, senza aprire il `.dmg` e sostituire l'app a mano. Non serve più l'archivio del team: chi ha la 1.46 o una precedente riceve la 1.47 come sempre, poi si aggiorna da solo.
- **Valori predefiniti**: archivio del team, indirizzo dell'helpdesk, server ntfy, repository delle procedure e utente SSH dei server nuovi non sono più precompilati; le installazioni esistenti mantengono i valori in uso.
- **Licenza MIT.**

### Corretto

- **Finestra di Skipper più protetta**: una politica di sicurezza dei contenuti impedisce che testo arrivato da un server possa eseguire codice nell'interfaccia o mandare dati altrove. Le trasformazioni dei box delle dashboard ora girano nel motore isolato già usato per gli avvisi in background.
- **Approvazione automatica dei comandi degli agenti**: durante i minuti di approvazione automatica chiedono comunque, ogni volta, i comandi che possono lanciare qualunque programma (redirezioni, sostituzioni, sudo, shell e interpreti, `curl` e gli altri comandi di rete). Diventano pericolosi anche `curl … | sh`, `nc -e`, `chmod +s` e le scritture in cron, systemd e `.bashrc`.
- **Plugin di Claude Code**: le risposte di Skipper all'hook sono firmate, e un altro programma che si mettesse al posto di Skipper sulla sua porta non può approvare comandi. Con Skipper chiuso, i comandi che nominano un server di produzione chiedono conferma nel terminale di Claude Code. Il plugin si riconfigura da solo all'avvio della nuova versione.
- **Tunnel web**: un sito aperto nel browser non può più leggere un device dietro un tunnel http facendo puntare il proprio nome a questo computer.
- **Database senza tunnel SSH**: MySQL e PostgreSQL verso un altro computer verificano il certificato del server; la casella **Non verificare il certificato TLS del database** serve per i server con un certificato autofirmato. Le connessioni esistenti non cambiano.
- **Scaricare una cartella**: un nome di file con `/` o `..` ricevuto dal server (SFTP, S3, FTP) ferma lo scaricamento invece di scrivere fuori dalla cartella scelta.
- **Comandi dell'agente**: `sort -o`, `tree -o`, `git diff --output` e le altre opzioni che scrivono un file si riconoscono anche raggruppate o abbreviate, e `git branch`/`git remote` che modificano il repository chiedono l'approvazione.
- **Pagine web affiancate**: a Skipper arrivano solo le scorciatoie previste (⌃Tab, ⌘⌥←/→, ⌘1-9, ⌘, ⌘\ ⌘⇧\ F1), non altri tasti inviati dalla pagina.
- **Archivio del team**: parametri della passphrase fuori misura in `team.json` rifiutati.

## [1.46.0] - 2026-12-10

### Aggiunto

- **Copiare file e cartelle** nei File: ⌘C (o tasto destro → **Copia**) e ⌘V (o **Incolla qui**) in un'altra cartella dello stesso server, con le cartelle intere. La copia si fa sul server, senza passare dal Mac (anche con gli account solo SFTP e su S3). **Duplica** ora c'è anche sui server, non solo su Questo Mac.
- **Comprimi ed Estrai** sui server SSH: tasto destro → **Comprimi** in .zip o .tar.gz, **Estrai** sugli archivi (.zip, .tar.gz, .tgz, .tar, .tar.bz2, .tar.xz, .gz), che non sovrascrive mai niente. **Estrai** c'è anche su Questo Mac.
- **Richieste da helpdesk: il cliente che riscrive.** Una seconda mail che non è una risposta (l'allegato dimenticato, «R: oggetto - Scusami…», o una risposta di Outlook senza riferimenti) non diventa più una richiesta nuova, se lo stesso mittente ha scritto con lo stesso oggetto negli ultimi 7 giorni o se è la stessa conversazione di Outlook. **Unisci a…**, nella pillola e nella Home, unisce a mano due richieste quando l'oggetto è diverso. L'indagine legge le mail di tutte le conversazioni della richiesta.
- Tasto destro nei File: **Copia nome** e, sulle cartelle, **Dimensione…** (spazio occupato e numero di file, sottocartelle comprese).

### Corretto

- **⌘A negli editor** (File, Testi, Note, SQL, API…) seleziona tutto il testo: prima in un file lungo prendeva solo la parte visibile. ⌘A funziona anche nella lista dei File (tutti gli elementi) e nel terminale (tutto lo storico). Restava il problema nelle finestre con una pagina web aperta, dove le voci del menu (⌘A compreso) non trovavano la finestra in primo piano.
- **Nuovo file**: il file appena creato si apre con il cursore già nell'editor, pronto per scrivere.

## [1.45.0] - 2026-12-10

### Aggiunto

- **Più app Laravel sullo stesso server**: nel form del server, **+ Aggiungi un'altra app sullo stesso server** (nome e cartella, es. `sinlog` e `magazzino` su Globex); la prima resta quella di serie e l'elenco si condivide con il team. Ogni risorsa sceglie a quale app appartiene. Con più app scegli su quale lavorare nella sezione Laravel (anche **Rileva dal .env** e il log in tempo reale), nei Log, nel Terminale (`{app}`, Artisan e agenti avviati da lì), nelle Procedure, nelle rotte dello strumento API e nella Nuova indagine, che la indovina se la segnalazione la nomina. Nei comandi `{app:nome}` indica un'app precisa. Gli agenti ricevono l'elenco delle app e possono leggere i log di ognuna.
- **Tutte le app**: nella Nuova indagine (quando non sai quale app sbaglia: l'agente guarda i log di ognuna e può proporre file in tutte), negli Errori Laravel e in Cerca della sezione Log (con l'app di ogni errore o riga) e nell'import delle rotte dello strumento API.
- **Mail ripulita prima dell'indagine**: prendendo una mail per un'indagine (Da Gmail…, Richieste da helpdesk) Skipper toglie avvisi legali e privacy, «Inviato da iPhone», banner «mail esterna», le icone piccole e i doppioni delle immagini ripetute nei messaggi. Poi Claude guarda le immagini e scarta loghi, icone dei social e firme grafiche, e toglie la firma da ogni messaggio senza riscrivere il testo del cliente. Le immagini scartate restano in fondo, grigie, con il motivo e **Rimetti**; **Ripristina la mail originale** rimette tutto. Si spegne in Impostazioni → Google.
- **CSV nei Testi e nell'editor dei file**: separatore riconosciuto da solo (anche il punto e virgola di Excel), una colonna per colore, la colonna sotto il cursore col nome dall'intestazione, avviso sulle righe con colonne in più o in meno, vista **Tabella** da sola o affiancata al testo.
- **Nuovi tipi di testo**: Caddyfile (colori, **Formatta** come `caddy fmt` e controllo delle graffe), JSON Lines (con il controllo riga per riga), Richieste HTTP, Twig / Jinja; unità di systemd, supervisor e mosquitto lette come INI.

### Modificato

- **Nuova indagine** propone di serie **Claude Code del Mac** invece dell'agente del server. Se Claude Code non è installato sul Mac viene proposto il primo agente del server; se scegli un agente del server, Skipper lo ricorda.

## [1.44.0] - 2026-12-09

### Aggiunto

- **L'agente chiude l'indagine**: a indagine finita, o quando glielo chiedi, l'agente (anche Claude Code del Mac) la chiude con l'esito: causa, prove, cosa è stato corretto o resta da fare, bozza di risposta al cliente. Nella storia compare «Chiusa da …»; la riapri tu dal dialogo.
- **Riprendere un'indagine**: un agente avviato dal terminale trova le indagini del server (`investigation_list`, `investigation_get`, utili anche per i casi simili) e si collega a una con `investigation_resume`, riaprendola se era chiusa. Claude Code di tutti i giorni, con «Accesso da Claude Code», le legge, ci scrive note e le chiude indicandole per id.
- **Richieste da helpdesk**: Skipper guarda ogni 2 minuti le mail arrivate all'indirizzo di assistenza del team (un gruppo Google, per esempio helpdesk@example.com), e Claude riconosce le richieste di assistenza e il server del cliente, partendo dal dominio del mittente. In basso compare una pillola con **La prendo io**, che prenota la richiesta per il team (vince chi arriva prima) e apre **Nuova indagine** già compilata con la mail di Gmail e gli screenshot. Quando un collega ne prende una, la sua pillola sparisce e un avviso dice chi l'ha presa. La classifica la fa il primo Mac acceso e la condivide nell'archivio cifrato del team, con il testo mascherato. Dopo un giorno la pillola si spegne e la richiesta resta nella nuova card **Richieste di assistenza** della Home; chiudendo l'indagine diventa risolta. Si accende in Impostazioni → Google.
- **Domini email del cliente** nel form del server: dicono di quale server sono le mail di un cliente. Si imparano da soli avviando un'indagine da una mail e si condividono con il team (prima il dominio era ricordato solo su un Mac).
- **Indagini condivise con il team**: sui server condivisi le indagini vanno nell'archivio cifrato del team e i colleghi le vedono nella Panoramica (con chi le ha aperte e **Solo le mie**). Nella barra laterale un numero viola dice quante indagini aperte dai colleghi ci sono su un server. Il testo originale della segnalazione e il collegamento a Gmail restano sul tuo Mac; vanno al team cosa riceve l'agente, screenshot, storia, stato ed esito.

## [1.43.1] - 2026-12-07

### Aggiunto

- **Lettura delle Notizie**: nel lettore e negli specchietti di Claude i pulsanti **A** rimpiccioliscono e ingrandiscono il testo (anche titoli e riassunto); il menu accanto sceglie il carattere con grazie e la larghezza della colonna (grigia quando il pannello è troppo stretto perché cambi qualcosa). Le scelte restano sul Mac. Il lettore mostra il tempo di lettura e una barra di quanto hai letto; **⤢** mette lettore o specchietto a tutta pagina, **Esc** torna all'elenco.

## [1.43.0] - 2026-12-04

### Aggiunto

- **Notizie**: una pagina nuova (barra laterale, sotto Note) che raccoglie le notizie degli argomenti che segui, divise per categoria. Le categorie pronte sono 15, in tre gruppi: Tecnologia, AI e Sviluppo; Economia e Finanza; Attualità e normative. Ognuna ha già le sue fonti italiane e inglesi. Le fonti si cambiano e se ne aggiungono di tue, anche una ricerca di Google News. Titoli e abstract restano nella lingua originale. Le notizie uguali di più testate compaiono una volta sola; si segnano come lette, si salvano, si cercano. Categorie e fonti restano sul Mac, non vanno al team, e si esportano in un file.
- **Specchietti di Claude**: **Riassumi** fa scrivere a Claude, in italiano, uno specchietto delle notizie di una categoria (24 ore o 7 giorni), con in evidenza quello che hai scritto in **Cosa ti interessa** e i link alle fonti. Gli specchietti restano salvati. **Riassumi in italiano** su una notizia legge l'articolo e lo riassume in poche righe.
- **Lettore delle Notizie**: il clic su una notizia ne mostra il testo dentro Skipper, a destra, con paragrafi e titoletti e senza menu né pubblicità; ⌘clic la apre nel browser, ↑ e ↓ passano alla precedente e alla successiva. **Riassumi in italiano** scrive il riassunto di Claude sopra il testo: il lettore torna in cima per mostrarlo, **↑ Riassunto** lo riporta in vista se scorri via, si copia, si toglie e resta per l'articolo finché Skipper è aperto. Con **Manda la schermata** la chat riceve l'articolo aperto.
- **Articoli più puliti nel lettore**: Skipper trova l'articolo come la modalità lettura dei browser, e prima toglie newsletter, avvisi sui cookie, pulsanti per condividere, briciole di navigazione e righe come «Translated by AI». **Ripulisci** chiede a Claude di togliere anche quello che resta e non fa parte dell'articolo, come biografie, domande suggerite e pubblicità, senza riscrivere il testo; **Mostra il testo completo** rimette tutto. In ⋯ → Impostazioni delle Notizie la pulizia di Claude può partire da sola a ogni articolo aperto.
- **Chiedi all'Assistente** su una notizia: la chat si apre con la domanda già cominciata, da completare.
- **Notizie in background e numero nella barra**: Skipper legge le fonti ogni 30 minuti anche a pagina chiusa, e accanto a Notizie un numero azzurro dice quante ne sono arrivate dall'ultima visita. Con la pagina aperta, le nuove compaiono in «N nuove · mostra».
- **Per rilevanza**: Claude valuta le notizie secondo «Cosa ti interessa» e le mette in ordine dentro ogni giorno (Oggi, Ieri…), anche quelle appena arrivate, da solo. Le da non perdere hanno una fiamma; quelle fuori dai tuoi interessi vanno in fondo al giorno, con la nota «fuori dai tuoi interessi», e non compaiono in «Da leggere» né nei numeri.
- **Filtri delle Notizie**: il periodo (Oggi, Da ieri, Ultimi 7 giorni, dalla mezzanotte), una sola testata (con la ricerca nel menu) e **In evidenza**, che lascia solo le notizie da non perdere e interessanti secondo Claude. **Togli i filtri** li spegne tutti.
- **Specchietto del mattino**: all'ora scelta Claude prepara da solo lo specchietto delle categorie scelte e arriva una notifica; si accende in ⋯ → Impostazioni delle Notizie.
- **Il feed da un sito**: in Fonti basta l'indirizzo del sito (anche senza https://), e Skipper trova i suoi feed.
- **Notizie nella Home**: le prime da leggere, quante sono le nuove e lo specchietto di oggi; un clic apre la notizia nel lettore.
- **Notizie per l'Assistente, Claude Code e le dashboard**: con `news_read` la chat, il Claude Code del Mac e i box delle dashboard leggono le stesse notizie («riassumimi le notizie AI di oggi»).
- **Menu di sinistra personalizzabile**: col tasto destro crei cartelle tue con nome e icona, rinomini anche quelle di Skipper, nascondi strumenti e cartelle che non usi (restano in ⌘K, si rimettono da **Mostra nascosti**) e ripristini il menu di partenza.
- **Voci tue nel menu di sinistra**: scorciatoie a una risorsa, a una sezione di un server («Initech · Log»), a una pagina web o a una dashboard, a una query salvata (si apre senza eseguirla), a un comando rapido (su produzione chiede conferma) o a un link. Si aggiungono col tasto destro, anche da una risorsa o da un server, e si trascinano come gli strumenti.
- **Incolla e mantieni lo stile** (<kbd>⌥</kbd> <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>V</kbd>, menu Modifica): la scorciatoia del Mac per incollare solo il testo, senza grassetto, colori e caratteri. Funziona nelle pagine web (per esempio in Gmail) e nei campi di Skipper; in Testi, Note e File incolla il testo così com'era copiato, senza spostare il rientro e senza trasformare un URL in link.
- **Elenco dei server a modo tuo**: dal pulsante nel campo Cerca scegli un filtro che resta (solo produzione, solo connessi, solo con avvisi, un tag), l'ordine dei server (per nome, ultimi usati o a mano trascinandoli), righe compatte e cosa mostrare sulla riga. I workspace si riordinano trascinandoli e si nascondono col tasto destro (la ricerca li trova comunque).
- **Tunnel e risorse da Claude Code**: con **Propone modifiche** acceso, il Claude Code del Mac può proporre nuovi tunnel (`propose_tunnel`, come le righe di `tunnels.conf`) e nuove risorse di un server (`propose_resource`: database, Redis, MQTT, schermo VNC, desktop remoto, Node-RED). Skipper le mostra in un dialogo con il motivo e le aggiunge solo con **Aggiungi**, anche per il team se il server è condiviso. La password di una risorsa la scrivi tu nel dialogo: Claude Code non la vede. Vale per qualsiasi server salvato, anche senza l'accesso degli agenti; cambiare o togliere tunnel e risorse resta nei form di Skipper.

### Corretto

- **Testi senza testi aperti**: con la finestra stretta i pulsanti «Nuovo testo», «Apri…» e «Testi chiusi di recente…» vanno a capo invece di uscire dai bordi.

## [1.42.0] - 2026-12-03

### Aggiunto

- **Scrivere nelle Note**:
  - <kbd>⌘B</kbd> e <kbd>⌘I</kbd> mettono e tolgono grassetto e corsivo;
  - <kbd>⌘⏎</kbd> trasforma la riga in una casella o la spunta;
  - <kbd>Tab</kbd> e <kbd>⇧Tab</kbd> rientrano le voci di elenco;
  - un indirizzo web incollato su del testo selezionato diventa un link.
- **Collegamenti tra note**: `[[` propone i titoli delle altre note. Nell'anteprima il collegamento apre la nota, oppure la crea se ancora non c'è.
- **Parole, caratteri e minuti di lettura** della nota, o della selezione, sopra il testo.
- **Scorciatoie a portata di mano**: la (i) nelle Note e in fondo ai Testi elenca le scorciatoie più utili dell'editor, compresi i più cursori (⌘ clic, ⌥ e trascina per la selezione a colonna, ⇧⌘L). Tenendo ⌥ il puntatore diventa una croce.
- **Rientro quando incolli** nei Testi e nelle Note: più righe incollate si spostano al livello del cursore e il rientro interno resta com'è. Il primo ⌘Z le riporta com'erano incollate.
- **Rientra righe** (⌥⌘\) in Strumenti dei Testi: rimette a posto il rientro delle righe selezionate secondo il linguaggio.
- **Node-RED** come risorsa del server: l'editor dei flussi si apre dentro Skipper, passando per la connessione SSH, senza aprire la porta 1880 né creare un tunnel. Funziona con e senza accesso (adminAuth): utente e password restano nel portachiavi. **Prova** dice la versione e se Node-RED chiede l'accesso. **Moduli** mostra i moduli della palette con gli aggiornamenti disponibili su npm, li aggiorna e ne installa di nuovi; gli agenti li propongono con `propose_nodered_module`. Si può **monitorare** come un database: se Node-RED non risponde arriva l'avviso. **Log** e **Riavvia** usano il servizio di Node-RED sul server (systemd o Docker), trovato da solo. **Schermo intero** lascia solo l'editor, che non compare tra le Pagine web.
- **Agenti, Claude Code e Node-RED**: leggono i flussi (`nodered_flows`, `nodered_flow`, `nodered_nodes`) e propongono modifiche con `propose_nodered`. Nella finestra della proposta vedi, flusso per flusso, i nodi nuovi, quelli rimossi e le proprietà cambiate. Il deploy parte solo se approvi, e solo se nessuno ha fatto un deploy dall'editor nel frattempo. Il pulsante **Assistente** nell'editor apre la chat già su quel Node-RED. In **Copie dei flussi** si vede chi ha fatto ogni modifica e, con **Cosa è cambiato**, cosa ha cambiato; le copie comprendono anche i deploy fatti dall'editor (le ultime 30). Gli agenti vedono cosa fanno i flussi con `nodered_debug` (messaggi dei nodi debug, errori, stato dei nodi, log di Node-RED) e `nodered_context` (variabili di contesto), e avviano un nodo inject con `nodered_inject`, dopo la tua approvazione, per provare una modifica.
- **Node-RED, documentazione dei nodi e controllo prima del deploy**: con `nodered_node_help` gli agenti leggono la documentazione di qualunque tipo di nodo, anche installato dalla palette, con l'aiuto, le proprietà, le uscite e i nodi di configurazione da usare. Le proposte vengono controllate prima di arrivare a te: un tipo di nodo che manca (col deploy fermerebbe tutti i flussi), fili verso nodi inesistenti e id ripetuti le bloccano; proprietà obbligatorie vuote e uscite sbagliate diventano avvisi nella finestra. I nodi nuovi senza posizione vengono messi in ordine nell'editor.
- **Node-RED di prova**: un'opzione della risorsa. Lì gli agenti pubblicano modifiche e avviano inject senza chiederti l'approvazione, quindi possono costruire e provare un flusso da soli. Ogni modifica arriva in una notifica e resta tra le Copie dei flussi. Non vale in produzione, e i moduli chiedono sempre.
- **Test dei flussi Node-RED**: suite di casi (un messaggio in un nodo, cosa deve uscire dagli altri) salvate in Skipper e lanciate da **Test** nell'editor o dagli agenti. Ogni esecuzione gira su una copia temporanea del flusso, isolata dall'esterno: i nodi che ricevono sono spenti, quelli che scrivono diventano stub. Il flusso vero non cambia. Gli agenti scrivono i test (`nodered_test_save`), li eseguono (`nodered_test_run`) e correggono il flusso finché passano.
- **Copia di un flusso Node-RED su un Node-RED di prova**: da **Copia su prova** nell'editor o dagli agenti (`nodered_copy_flow`). Il flusso arriva con i subflow e i nodi di configurazione che usa: quelli che la destinazione ha già con lo stesso nome si riusano, gli altri arrivano senza password. Se manca un modulo la copia non parte e dice quale installare. Serve a modificare e provare un flusso di produzione senza toccarlo.

### Corretto

- **⌘B** in un editor non apre e chiude più la barra laterale.
- **Testi**: nel menu del linguaggio in fondo «Testo» compariva due volte.
- **Rientro nei file con i tab** (Testi ed editor dei file): Invio e Tab inserivano spazi. Ora seguono il file, con i tab o con lo stesso numero di spazi.

## [1.41.0] - 2026-12-02

### Aggiunto

- **Seriale** in Questo Mac: le porte seriali del Mac (adattatori USB-seriale FTDI, Prolific, CP210x, CH340, Arduino ed ESP32) e i server seriali di rete in TCP. Ogni porta si vede come **terminale**, per la console di switch, router e firewall, o come **messaggi** con l'ora in testo, esadecimale o tutti e due. Si invia in testo o in esadecimale, con la fine riga scelta e i comandi rapidi. Nella barra ci sono velocità cambiata al volo, Break, DTR, RTS e le linee del modem. **Registra** scrive un file con l'ora di ogni riga, e i messaggi si esportano in TXT o CSV. Le impostazioni si salvano come profili, e una porta scollegata si riapre da sola quando l'adattatore torna.
- **Claude Code e la seriale**: con l'accesso da Claude Code, Claude Code legge le porte aperte in Skipper («Vede cosa hai aperto») e propone cosa inviare («Propone modifiche»). L'invio parte solo quando lo approvi, vedendo i byte esatti.

### Corretto

- **Note**: due salvataggi della stessa nota nello stesso millesimo di secondo avevano la stessa revisione, quindi una finestra rimasta indietro poteva non accorgersi della modifica. Ora ogni salvataggio ha una revisione successiva alla precedente.

## [1.40.0] - 2026-12-02

### Aggiunto

- **Sessioni di Claude Code nella Home**: con il plugin di Accesso da Claude Code installato, la Home elenca le sessioni di Claude Code aperte su questo Mac (Terminale di Skipper, iTerm, VS Code, tmux) con progetto, branch e stato: al lavoro, in attesa di un permesso, finita. Un clic porta alla linguetta del terminale o apre un terminale nella cartella. Il widget Claude nella barra dei menu scrive **2 ATTESA** finché due sessioni aspettano un tuo permesso.
- **Controllo dei comandi di produzione**: i comandi `ssh`, `scp`, `rsync` e `sftp` che Claude Code sul Mac sta per lanciare verso un server di produzione di Skipper (anche con un alias di `~/.ssh/config`) aspettano che tu li consenta in Skipper e finiscono nel registro produzione. Acceso di serie, in Impostazioni → Accesso da Claude Code; con Skipper chiuso Claude Code lavora come sempre.
- **Versioni delle Note e dei Testi**: Skipper tiene i testi precedenti di ogni nota e dei testi non salvati, al massimo uno ogni 10 minuti mentre scrivi e sempre quando un testo si svuota o perde più di metà. L'orologio sopra la nota (nei Testi, tasto destro sulla scheda → **Versioni…**) li mostra a confronto con il testo di adesso, con **Ripristina**. Restano tutte le versioni delle ultime 24 ore, poi una al giorno per un mese e una alla settimana fino a sei mesi.
- **Note eliminate e testi chiusi recuperabili**: una nota eliminata va in **Eliminate di recente**, in fondo all'elenco; un testo chiuso senza salvare va in **Altro → Testi chiusi di recente…**. Si ripristinano per 30 giorni. Versioni e cestino si possono anche cancellare davvero, per esempio dopo aver incollato una password.
- **Riepilogo delle ore a fine giornata**: alla fine dell'orario di lavoro una notifica con le ore di oggi ancora da registrare e **Registra con l'Assistente**. Si accende in Impostazioni → Assistente → Ore lavorate.

### Corretto

- **Note sovrascritte da un'altra finestra**: con la stessa nota aperta in due finestre di Skipper, una modifica in quella rimasta indietro (anche solo puntina o Fatto) poteva rimettere il testo vecchio, o vuoto, sopra quello nuovo. Ora le altre finestre si aggiornano subito. Se una nota è cambiata altrove mentre la scrivevi, Skipper lo segnala e tiene l'altro testo tra le Versioni. Lo stesso vale quando l'Assistente aggiunge qualcosa mentre scrivi.
- **Testi**: un salvataggio non riuscito viene ripetuto, invece di perdersi senza avvisi.

## [1.39.0] - 2026-12-01

### Aggiunto

- **Chiudi tutto sul server**: col tasto destro su un server, **Chiudi tutto** chiude le risorse connesse, Terminale, File e gli altri strumenti e spegne i tunnel, così il pallino verde si spegne senza entrare nel server a chiudere il terminale. Prima c'era solo **Disconnetti tutte le risorse**, che lasciava aperti terminali e tunnel e compariva solo con una risorsa connessa.
- **PostgreSQL, scelta del database**: accanto a **Schema** la tendina **DB** elenca i database del server; scegliendone uno la risorsa si ricollega a quello, senza modificarla, fino alla chiusura di Skipper.

## [1.38.2] - 2026-11-30

### Corretto

- **Caratteri scambiati nei terminali affiancati**: cambiando finestra o linguetta con due terminali nella vista affiancata, uno dei due poteva mostrare caratteri sbagliati al posto del testo (era il ridisegno automatico della 1.38.1, fatto per un terminale solo). Ora si ridisegnano tutti insieme; anche **Ridisegna** nel menu del tasto destro rimette a posto tutti i terminali.

## [1.38.1] - 2026-11-30

### Corretto

- **Terminali neri o con caratteri a caso**: a volte un terminale restava nero con qualche carattere sparso (si vedevano solo gli sfondi, come la barra di tmux) e non tornava a posto né scrivendo né ridimensionando. Ora il terminale si ridisegna da solo quando la finestra torna in primo piano o il terminale torna visibile, e torna a disegnare tutto anche se WebKit gli toglie la scheda grafica. Se capita ancora: **Ridisegna** nel menu del tasto destro, oppure spegni **Accelerazione GPU** in Impostazioni → Terminale.

## [1.38.0] - 2026-11-28

### Aggiunto

- **Notifiche delle pagine affiancate**: una pagina web affiancata (per esempio Tracker) mostra il numero rosso delle notifiche da leggere sulla sua linguetta in basso a destra e sulla striscia della vista affiancata nascosta. Le notifiche contano come lette solo quando il lato della pagina è quello attivo: lavorando sull'altro lato non si perdono più.
- **L'Assistente scrive nei Testi**: «mettimi questa guida in Testi» apre una nuova scheda dei Testi di Questo Mac con il contenuto, non salvata (come già faceva Claude Code dall'esterno). Vale anche per la chat delle pagine di Servizi MCP.
- **La chat dell'Assistente come Claude Code dall'esterno**: scrive comandi e apre terminale e file anche su **Questo Mac**; con **Vede cosa hai aperto** acceso legge cosa hai in primo piano, i terminali aperti e i Testi; con **Procedure** acceso usa le procedure dei server, con il lotto da approvare in Skipper. Gli interruttori sono quelli di Impostazioni → Accesso da Claude Code.
- **Desktop remoto di Windows, appunti condivisi**: copi sul Mac e incolli sul PC con Ctrl+V, copi sul PC con Ctrl+C e incolli sul Mac, testo e immagini, senza i pulsanti **Appunti** e **Dal PC**. Anche i file copiati nel Finder con ⌘C: sul PC si incollano con Ctrl+V nella cartella che vuoi. Prima gli appunti non passavano proprio: il visore non apriva il canale degli appunti dentro Skipper.
- **Desktop remoto di Windows, file sul Desktop**: i file trascinati sullo schermo o scelti con **Invia file** finiscono da soli sul Desktop del PC, senza incollarli a mano (la finestra del Desktop che Skipper apre per incollarli si richiude quando sono arrivati); se il PC non lo permette, Skipper lo dice e si incollano con Ctrl+V come prima.
- **Note, etichette in una riga**: le etichette sopra l'elenco stanno su una riga sola; le altre sono in **+N**, un menu con tutte le etichette e il loro conteggio, da filtrare scrivendo.

### Corretto

- **Note**: il pulsante **Fatto** c'è solo nei Da fare (una nota o una riunione già segnata come fatta ha **Riapri**; nel riquadro del promemoria ha **Chiudi**); in **Affiancato** testo e anteprima scorrono insieme, anche nell'editor dei file Markdown.
- **Chat delle pagine di Servizi MCP**: le viste, le query e i comandi che la chat apriva per te non comparivano.

## [1.37.0] - 2026-11-27

### Aggiunto

- **Skipper nel Claude Code di tutti i giorni**: **Aggiungi a Claude Code** (Impostazioni → Accesso da Claude Code) installa il plugin `skipper`, con le istruzioni su quando usarlo e i comandi `/skipper:come-si-fa` e `/skipper:indagine`. Claude Code ora risponde alle domande su Skipper leggendo il manuale, usa le Note e ti passa le cose aprendole in Skipper senza eseguirle: una query in una scheda, un comando in un terminale di un server o di Questo Mac (senza Invio), un testo nei Testi, una vista, una nuova indagine. Porta, token e nuove versioni di Skipper aggiornano il plugin da soli.
- **Claude Code vede cosa hai aperto** (da attivare in Impostazioni → Accesso da Claude Code): legge cosa hai in primo piano in Skipper, le ultime righe dei terminali aperti e i Testi, anche non salvati, con password e dati personali mascherati. Puoi chiedere «cosa dice l'errore nel mio terminale?» senza copiarlo.
- **Claude Code propone modifiche** (da attivare in Impostazioni → Accesso da Claude Code): SQL, Redis, file dell'applicazione e richieste API che scrivono, sui server con l'accesso degli agenti, come proposte che approvi in Skipper con l'anteprima. Mai una shell.
- **Claude Code usa le procedure** (interruttore **Procedure**, a parte): dal Claude Code dei tuoi progetti, «crea su cliente-uno gli utenti di questo Excel» prepara e controlla i dati, poi manda il lotto da approvare in Skipper, come **Usa Claude Code del Mac**. Le password restano in Skipper.
- **Tunnel: Duplica e riordino**: l'icona **Duplica** di un tunnel apre sotto di lui il modulo già compilato (nome «(copia)», la porta libera successiva) per crearne uno simile; trascinando la maniglia a sinistra si cambia l'ordine dei tunnel, condiviso con il team se il server lo è.

### Corretto

- **«Spiega le ultime righe» del terminale** (e il contesto dato all'Assistente): in un terminale appena aperto, con il testo solo in alto, non arrivava nessuna riga.
- **Barra della Dashboard**: la ricerca, il periodo e il pulsante **Controlla** avevano tre altezze diverse; ora sono alti uguali.

### Modificato

- **Terminale di un agente**: la scheda si chiama «agente - <server>» (anche per Claude Code del Mac, le indagini e le procedure), non più «Questo Mac (2)».
- Il server MCP di «Accesso da Claude Code» si chiama `skipper` (era `connector`). Installando il plugin la vecchia registrazione viene tolta; eventuali permessi di Claude Code scritti per `mcp__connector__…` vanno riscritti.

## [1.36.0] - 2026-11-26

### Aggiunto

- **Nuova chat meno brusca**: nell'Assistente e nelle chat delle dashboard il **+** diventa **Nuova chat**, che chiede conferma quando c'è già una conversazione e per 15 secondi si può annullare (Claude ricorda tutto). Nuovo **Riassumi e ricomincia**: Claude riassume la chat lunga e una chat nuova riparte da lì.
- **Filtri nei box delle dashboard**: sopra le righe di tabelle ed elenchi una ricerca e un pulsante per ogni valore delle colonne con pochi valori (gruppo, stato…), con il conteggio; un clic tiene solo quelle righe, ⌥+clic su una cella filtra su quel valore. Restano nel box e li può impostare anche la chat («metti i filtri per gruppo»).
- **Griglia di stato**: nuovo tipo di box con una tessera colorata per ogni monitor, server o servizio, raggruppate con quante sono giù, **Solo problemi** e filtri per gruppo. Basta chiederla alla chat («i monitor di Uptime Kuma come griglia di stato»).
- **Colori a regole nelle tabelle**: la chat colora le celle secondo il valore («uptime sotto 99,5 in arancio, sotto 98 in rosso») con un pallino davanti al valore vero, invece di mettere emoji nei dati.
- **Chiedi su questa riga**: tasto destro su una riga di un box (o ✨ **Chiedi** nel suo dettaglio) per fare una domanda alla chat con tutti i campi di quella riga.
- **Variabili delle dashboard**: scelte in cima alla dashboard («Periodo», «Cliente», «Gruppo») che la chat aggiunge e usa nei box; cambiando valore si aggiornano subito i box che le usano, ⌥+clic su una cella sceglie quel valore. Gli avvisi usano i valori predefiniti; verso le API partono solo i valori dell'elenco.
- **Dashboard a schermo intero**: il pulsante ⤢ (o ⌘K) mostra solo i box a tutto schermo, per un monitor in ufficio, con aggiornamento ogni 1/5/15 minuti e rotazione tra le dashboard ogni 30 secondi – 5 minuti; Esc per uscire.
- **Esporta e importa le dashboard**: dal tasto destro della pillola una dashboard diventa un file da tenere o passare a un collega (server e richieste per nome, nessun segreto); **Importa da file…** la ricrea, saltando i box di cui su questo Mac manca la fonte e dicendo perché; gli avvisi importati restano sospesi.
- **Box ridimensionabili**: trascinando l'angolo in basso a destra di un box se ne sceglie la misura sulla griglia della dashboard (da 1 a 6 colonne, quante righe si vuole); doppio clic torna alle misure del menu. Al rilascio il box resta della misura scelta, senza tornare per un attimo a quella di prima.
- **Duplica e sposta**: dal menu di un box **Duplica** e **Sposta nella dashboard**; dal tasto destro della pillola **Duplica** la dashboard intera (gli avvisi delle copie restano sospesi).
- **Annulla le modifiche della chat ai box**: Skipper tiene le versioni precedenti di ogni box cambiato dalla chat; dal menu del box **Annulla l'ultima modifica della chat** o **Versioni precedenti…**. Dal tasto destro della pillola, **Box tolti di recente…** rimette un box tolto per sbaglio.
- **Dati vecchi ed errori nei box**: se un aggiornamento non riesce il box tiene gli ultimi dati con una striscia «Aggiornamento non riuscito alle … · dati delle …», **Riprova** e **Sistemalo**; l'ora del box diventa arancio quando i dati sono scaduti, e tornando sulla finestra i box scaduti si aggiornano da soli.
- **«L'Assistente sta lavorando…»** sulle dashboard personali mentre la chat le cambia, anche a chat chiusa; i box nuovi o cambiati vengono evidenziati e la dashboard scorre fino a loro.

### Corretto

- **Box nuovi delle dashboard personali**: un box aggiunto dalla chat a lato della dashboard compariva solo dopo un'altra modifica o riaprendola; ora compare subito.
- **Intestazione delle tabelle nei box**: scorrendo, l'intestazione restava staccata dal bordo del box (una fascia vuota sopra, le righe che passavano dietro) e le etichette di stato stavano più in alto del testo.

### Modificato

- **Il nome Skipper anche sui server**: le nuove sessioni tmux dei terminali si chiamano `skipper-…` invece di `connector-…`; quelle aperte prima restano di Skipper e le schede salvate ci si riagganciano come prima. Hanno il nome Skipper anche il client id MQTT predefinito (`skipper-…`), le copie delle unit systemd (`….skipper-<data>.bak`) e i file temporanei che Skipper crea sui server.

## [1.35.0] - 2026-11-26

### Aggiunto

- **Azioni del Finder nei File di Questo Mac**: il tasto destro su un file ha **Apri con** (le app che lo aprono, con la loro icona e quella predefinita in cima, più **Altra app…**), **Anteprima rapida** e **Mostra nel Finder** (anche per più elementi); su file e cartelle anche **Duplica** («nome copia», accanto all'originale) e **Comprimi** (uno .zip come quello del Finder, «Archivio.zip» per più elementi). Tasto destro nello spazio vuoto: **Mostra la cartella nel Finder**.
- **Dashboard personali e chat verso servizi in http su NetBird**: un segreto (token, chiave) ora parte anche in http verso un peer NetBird, per esempio `http://office-docker:3001`, se NetBird è connesso sul Mac: il traffico è già cifrato dal tunnel. Skipper controlla che il nome porti davvero a un peer della rete e si collega a quell'indirizzo; senza NetBird resta solo https.

## [1.34.0] - 2026-11-26

### Aggiunto

- **Dashboard personali**: oltre al Monitoraggio, la Dashboard tiene quante dashboard vuoi (una pillola ciascuna), con tabelle, elenchi, numeri chiave e grafici che mettono insieme i dati dei tuoi servizi MCP, delle ore lavorate e delle API dei portali che usi. Le costruisce l'Assistente in chat («fammi una dashboard Vendite con gli ordini di oggi e i ticket aperti»); poi Skipper aggiorna i box da solo, senza Claude. Si aprono anche nella vista affiancata, per vederne due insieme, e sono in ⌘K. Ogni dashboard ha la sua chat a lato (**Chat**, in alto), come le pagine di Servizi MCP: si chiede lì cosa aggiungere o cambiare e i box compaiono subito accanto.
- **API dei portali dalla chat**: l'Assistente salva e prova richieste GET nella tua raccolta di **Questo Mac → API** (cartella «Dashboard»). I token non passano mai dalla chat: li scrivi tu in una finestra di Skipper, legati all'indirizzo a cui si possono mandare (**Solo per**, accanto al lucchetto delle variabili segrete); verso altri indirizzi o in http Skipper non li invia e nelle risposte li sostituisce con ••••. La prima chiamata verso un indirizzo nuovo chiede il tuo permesso.
- **Accesso OAuth ai portali**: un ambiente di **Questo Mac → API** può collegarsi a un portale con OAuth 2 (accesso nel browser o credenziali dell'app); le richieste usano `{{oauth_token}}`, che Skipper rinnova da solo e manda solo all'host indicato. Lo imposta l'Assistente, tu fai l'accesso in una finestra di Skipper; nell'ingranaggio degli ambienti **Collega**, **Ricollega** e **Scollega**.
- **Avvisi delle dashboard personali**: chiedi alla chat «avvisami se gli ordini di oggi sono meno di 10» e il box viene controllato da solo ogni tot minuti, anche con la dashboard e la finestra chiuse (Skipper aperto o nella barra dei menu), senza Claude e in un motore JavaScript isolato. Quando la condizione diventa vera arrivano la notifica di macOS, un pallino rosso sulla dashboard e su **Dashboard** nella barra laterale, e il messaggio su ntfy (nuovo **topic degli avvisi delle dashboard**) e Google Chat; un'altra quando torna a posto. Dal menu del box: **Controlla ora**, **Sospendi** e **Togli l'avviso**.
- **Come è fatto Skipper nella Guida**: in fondo all'indice della Guida c'è la documentazione tecnica (architettura, convenzioni, note su decisioni e trappole, sicurezza, sviluppo, rilascio), la stessa di `docs/tecnico` nel repository.
- **Avviso brave dei colleghi riducibile**: la voce bianca «acceso da …» che compare quando un collega accende sudo senza password su un server del team si riduce con l'icona a destra in una bolla con il suo nome e il tempo che manca, accanto alla tua; un clic la riapre.
- **Occhio nei campi password**: nella finestra Brave e in ogni finestra che chiede una password, l'occhio a destra mostra quello che hai scritto prima di confermare.

### Corretto

- **Modalità brave che chiedeva ancora la password**: una regola sudoers che concede tutto all'utente con password, in fondo a `/etc/sudoers` (dopo `@includedir`), vince sulla regola di Skipper perché viene letta dopo. Con **Tutto** la regola ora contiene anche `Defaults:<utente> !authenticate`, che vale in qualsiasi ordine. Se sudo chiede comunque la password (per esempio con **Solo servizi**), Skipper toglie subito la regola invece di lasciarla fino alla scadenza e dice quale riga la annulla.
- **Avviso brave dei colleghi sparito**: se avevi ridotto la barra rossa e restavano accese solo regole dei colleghi, non si vedeva nessun avviso; ora resta la loro bolla.

## [1.33.0] - 2026-11-25

### Aggiunto

- **Nascondere la vista affiancata senza chiudere le linguette**: il pulsante in fondo a destra nella barra delle linguette (o <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>\</kbd>, o il tasto destro su una linguetta) lascia tutta la finestra al lato sinistro; le linguette restano aperte e vive, e una striscia sul bordo destro le riapre con un clic. Le riaprono anche ⌘1…⌘9, ⌘K e **Affianca**; lo stato resta al riavvio.
- **Tasto destro ovunque con il menu di Skipper**: nei campi di testo e negli editor **Taglia**, **Copia**, **Incolla** e **Seleziona tutto**, su un testo selezionato **Copia**, altrove nessun menu. Non compare più il menu di sistema con voci come Ricarica o Inserimento automatico (le pagine web tengono il loro).

### Corretto

- **Nome del file da scaricare**: il `.dmg` ora si chiama `Skipper-x.y.z-macOS.dmg`; fino alla 1.32.1 si chiamava ancora `Connector-…`. L'aggiornamento dall'app funziona come prima.

## [1.32.1] - 2026-11-24

### Aggiunto

- **Memoria dell'Assistente**: le regole e le preferenze che chiedi alla chat di ricordare («ricordati che…», «non … mai») restano e ogni chat successiva le riceve all'avvio, sia ⌘J sia le chat di Servizi MCP. Una parte generale e una per ogni servizio MCP, che arriva solo alle chat di quel servizio; le salva la chat e te lo dice, e le correggi in **Impostazioni → Assistente → Memoria**.
- **Progetti esclusi dalle Ore lavorate**: in **Impostazioni → Assistente → Ore lavorate** i progetti da non contare mai (per esempio quelli personali), per nome di cartella o percorso. Se lo dici alla chat («non considerare mai progetto-x e blog») li aggiunge lei: vale per ogni chat successiva, per i box della dashboard e per il terminale.

### Corretto

- **Servizi MCP in una linguetta stretta**: con il pannello Chat/Strumenti/Registro aperto, l'intestazione della dashboard finiva sotto le linguette del pannello; ora, se non c'è spazio per entrambi, il pannello occupa tutta la pagina.
- **Chat e Note**: una regola data alla chat («non considerare mai…») finiva in una nota, che nessuno rilegge e non cambia niente; ora la chat le Note le usa solo per le tue note: le regole vanno nella memoria e i progetti da non contare nei progetti esclusi.

## [1.32.0] - 2026-11-24

### Aggiunto

- **Più finestre**: <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>N</kbd> (menu File → Nuova finestra, o ⌘K) apre un'altra finestra di Skipper con tutta l'app, per esempio per tenere un server su un secondo monitor. Connessioni e impostazioni sono in comune; una pagina web si sposta nella finestra da cui la apri (nell'altra compare **Mostrala qui**) e torna nella principale quando chiudi la finestra; anche i [Testi](docs/manuale/093-questo-mac.md#testi) si spostano nella finestra da cui li apri, dopo che quella che li aveva ha salvato tutte le schede (**Mostrali qui** per riprenderli). Chiudendo una finestra si chiudono i suoi terminali e le sue query. Ogni finestra ha la sua sessione e, con «Come alla chiusura», all'avvio tornano anche le altre finestre aperte quando sei uscito, nello stesso posto e com'erano.
- **⌘1…⌘9 per le linguette di destra** della vista affiancata: ⌘1…⌘8 la linguetta con quel numero, ⌘9 l'ultima, anche mentre scrivi in un terminale o in una pagina web.
- **Menu di Skipper** nella barra del Mac, in italiano: **File** (nuova finestra, server, risorsa, pagina web, nota, testo), **Vista** (barra laterale, Assistente, tema, zoom), **Vai** (Home, Indietro, Dashboard, Questo Mac, Note, Password, altro lato, linguette), **Finestra** con l'elenco delle finestre aperte, **Aiuto** (Guida, Novità, tutorial, esporta i log) con la ricerca nei menu; **Impostazioni…** e **Cerca aggiornamenti…** nel menu Skipper.

### Modificato

- **Terminale**: ⌘1…⌘9 non scelgono più la scheda del terminale (ora sono delle linguette di destra); tra le schede restano ⌘← e ⌘→.
- **Note in un pannello stretto**: senza spazio per testo e anteprima affiancati restano solo **Modifica** e **Anteprima**, e chi aveva scelto Affiancato vede Modifica (prima vedeva l'anteprima); Affiancato torna appena c'è spazio.

### Corretto

- **Terminale con tmux**: il tasto destro apriva insieme il menu di Skipper e quello di tmux (Horizontal Split, Swap, Kill…); ora solo quello di Skipper.
- **Italiano anche nelle parti di macOS**: la ricerca del menu Aiuto («Cerca», «Voci di menu»), le voci che macOS aggiunge al menu Modifica (Dettatura, Emoji e simboli) e le finestre Apri e Salva erano in inglese, perché l'app non dichiarava la sua lingua.

## [1.31.0] - 2026-11-24

### Aggiunto

- **Server MCP nella chat dell'Assistente**: in **Impostazioni → Assistente → Server MCP** aggiungi altri server MCP (per esempio il gestionale dei task e delle ore) con URL e token, o li **importi da Claude Code** (`~/.claude.json`); la chat li usa senza chiedere conferma e in cima mostra se sono connessi. I token restano nella cassaforte di Skipper.
- **Ore lavorate da Claude Code**: Skipper ricostruisce dalle sessioni di Claude Code (sui server di sviluppo via SSH e su questo Mac) quanto hai lavorato a ogni progetto, giorno per giorno, nel tuo orario e con il lavoro in parallelo diviso, al massimo 8 ore al giorno. Al Claude Code del terminale (con l'Accesso da Claude Code) o alla chat dell'Assistente chiedi «proponimi le ore di oggi da registrare in Tracker»: abbina i task, ti mostra la tabella e registra dopo il tuo sì; i task scelti vengono ricordati per progetto. Orario e fonti in Impostazioni → Assistente → Ore lavorate.
- **Servizi MCP**: i server MCP stanno nella barra a sinistra, in una cartella come le Pagine web; ognuno apre la sua **dashboard** di box che chiamano gli strumenti del server direttamente, senza Claude, con il risultato in tabella, elenco o testo. I box si aggiungono dal pannello Strumenti (modulo dai parametri, anche con valori `{{nome}}` chiesti ogni volta), si spostano trascinandoli, si ridimensionano, si aggiornano da soli o con un clic e si lanciano dalla palette ⌘K. Ogni pagina ha una **chat** con il Claude Code del Mac e gli strumenti di quel server: risponde alle domande («quali task ho, per priorità?») e costruisce box su richiesta («le ore di oggi come grafico a barre»), anche elenchi, numeri chiave e grafici a linee, che poi Skipper aggiorna da solo senza Claude; un box rotto si sistema con un clic. Le tabelle dei box hanno l'intestazione in evidenza, le righe a zebra, numeri a destra, date abbreviate, stati e priorità come etichette colorate, link cliccabili, ordinamento con un clic sull'intestazione, colonne ridimensionabili e da nascondere e il dettaglio della riga con un clic. Anche le altre viste sono più ricche: elenchi con stato colorato, voci fatte, valori a destra, gruppi e link; numeri chiave con formato (ore, %, €), variazione, obiettivo e andamento; grafici con riquadro al passaggio, barre orizzontali e impilate, valori, legenda cliccabile, punti e area; nuove viste a **ciambella**, **avanzamento** e **linea del tempo** della giornata. I box possono avere **azioni sulle righe** («Fatto», «+1h», «Apri»), create dalla chat; ogni strumento ha un **permesso** (Sempre, Chiedi, Mai) rispettato da chat, box e azioni, con la conferma in una finestra e, per server, «Scritture con conferma»; il **Registro** di ogni pagina elenca le chiamate fatte da Skipper con parametri ed esito. Chat, Strumenti e Registro stanno in un pannello a lato, che si apre e chiude con un solo pulsante in alto a destra.
- **Log di diagnostica**: in **Impostazioni → Diagnostica** si accendono (spenti di default) dei log di tutto Skipper in un file: pagine web, download, connessioni, attività in background ed errori dell'interfaccia. **Esporta per l'assistenza** li mette in un file nella cartella Download da mandare a chi aiuta. Senza password né token: degli indirizzi restano solo sito, percorso e nomi dei parametri.
- **Disposizione all'avvio**: in **Impostazioni → Avvio e comportamento → All'avvio mostra** si sceglie **Come alla chiusura** (la pagina a sinistra e le schede a destra com'erano), **Home** o **Disposizione scelta**: disponi le pagine come vuoi e premi **Usa la disposizione attuale** (anche da ⌘K); poi le schede di destra si riordinano, si tolgono e si sceglie quella in primo piano. All'avvio le risorse mostrate si connettono da sole.
- **⌘\\ per cambiare lato** nella vista affiancata: il lato sinistro o destro diventa quello attivo e la tastiera va nel terminale o nell'editor dove l'avevi lasciata; funziona anche dentro una pagina web e da ⌘K.
- **Linguette di destra con un nome**: nella vista affiancata un doppio clic su una linguetta (o tasto destro → **Rinomina…**) le dà un nome tuo, che resta anche al riavvio; **Nome automatico** torna a quello di Skipper.

### Modificato

- **All'avvio** Skipper riapre ora la pagina che avevi a sinistra e le schede di destra (prima la Home, o l'ultima risorsa). Per ripartire dalla Home: Impostazioni → Avvio e comportamento → **Home**. Chi partiva dalla **Dashboard** ritrova una disposizione scelta con la Dashboard a sinistra. «Riapri la sessione precedente» vale ora per connessioni, query e terminali.
- **Impostazioni → Spiega le analisi di Host prima di avviarle**: una casella per ogni analisi (CPU e memoria, Spazio su disco, Sistema, Diagnosi dei servizi) al posto della scritta fissa «sempre»; prima si poteva solo riattivare il riquadro dopo un «Non chiedere più».
- **Note in un pannello stretto** (affiancate o in una finestra piccola): l'elenco si chiude da solo e si apre sopra la nota con il pulsante accanto al titolo; **Affiancato** mostra l'anteprima finché non c'è spazio per entrambi; i comandi della nota sono più compatti. Anche su schermo largo l'elenco si può nascondere.

### Corretto

- **Vista affiancata**: con ⌘\\ o cambiando linguetta verso un pannello senza terminale né editor in vista (per esempio le Note in anteprima), la tastiera restava nel terminale dell'altro lato; ora passa al pannello mostrato.
- **Vista affiancata**: passando da una linguetta all'altra (clic, ⌘⌥← ⌘⌥→, ⌃Tab) la tastiera entra subito nel pannello mostrato, nel terminale o nell'editor dove l'avevi lasciata; prima bisognava cliccarci dentro.
- **Impostazioni → Diagnostica**: il percorso del file dei log non finisce più sotto i pulsanti, che su una finestra stretta vanno a capo.
- **Pagine web**: gli allegati che il sito manda da scaricare ma che WebKit sa mostrare (PDF, immagini, testo, come quasi tutti gli allegati di Gmail) si scaricano in Download; prima venivano aperti in modo invisibile e sembrava che il clic non facesse niente.

## [1.30.0] - 2026-11-23

### Aggiunto

- **Salva come nota** nei Testi: un testo diventa una nota (la prima riga come titolo, il codice in un blocco formattato) e si apre nelle Note.
- **Note completate**: le note fatte stanno in fondo all'elenco sotto **Completate**, dalla più recente, con il giorno e l'ora in cui sono state segnate; quando sono nascoste, una riga in fondo dice quante sono e le mostra.
- **Sezione Laravel** nella barra del server: stato e azioni dell'app (prima in Host), per ogni database e Redis i link a code, job falliti e migrazioni, il log in tempo reale, gli errori, Artisan, le rotte e il `.env`. In Host resta una riga con lo stato dell'app.
- **Salva come procedura** nei comandi su più server: il comando diventa una bozza di procedura di un passo, con un campo per ogni `{{nome}}`. Dalla finestra dei comandi rapidi un comando si apre nei comandi su più server.
- **Valori nei comandi rapidi**: `{{nome}}` in un comando rapido fa chiedere il valore quando lo lanci, come nei comandi su più server e nelle Procedure.

### Modificato

- **Barra laterale**: **+ Aggiungi risorsa** compare in fondo alle risorse di ogni server, non solo quando non ce ne sono; nelle Pagine web il **+** accanto al titolo lascia il posto a **+ Aggiungi pagina web** in fondo all'elenco, che c'è anche nel tasto destro sul titolo della cartella e su una pagina.
- **Cartella di Skipper sui server**: i token degli agenti, i brief delle indagini e le copie dei file prima di «Applica» vanno in `~/.cache/skipper/` (prima `~/.cache/connector/`, dove restano le copie già fatte). Anche la cache su questo Mac si chiama `skipper`.
- **Assistente e agenti, due soli nomi**: «Assistente» per i pulsanti ✨, ⌘I e la chat ⌘J (il Claude Code del Mac dentro Skipper), «Agente» per ciò che lavora su un server (pulsante Agente, Nuova indagine, Agente su tutti i server, modalità brave). I pulsanti «Chiedi a Claude Code» di Spazio su disco, CPU e memoria, Sistema e Servizi diventano «Indaga con un agente» (su Questo Mac «Apri Claude Code qui»); nuova categoria **Impostazioni → Agenti** con Accesso da Claude Code e Modalità brave; il primo avvio dell'Assistente spiega la differenza tra ✨ e chat; le proposte della chat non dicono più «agente»; nel registro la chat è «Assistente (chat)». Il manuale ha una tabella «Assistente o agente?» e ⌘J/⌘I tra le scorciatoie.
- **Attività in background** (Impostazioni): ogni voce ha il link alla pagina della funzione (Dashboard, Barra dei menu, Connessioni) e c'è la riga per accendere o spegnere il **widget Claude**, che il manuale già descriveva.
- **Stato del server in Host**: in cima a Host il riquadro **Monitoraggio** raccoglie l'ultimo controllo del server con i motivi, le sue risorse monitorate con un avviso, la previsione del disco, NetBird, la manutenzione, i grafici delle ultime 24 ore / 7 / 30 giorni e la heatmap degli ultimi 30 giorni, anche quando il server non risponde in SSH. La Panoramica ha al suo posto una riga **Stato** con il link a Host; nella Dashboard la scheda del server apre Host.
- **Conferme in produzione uguali ovunque**: titolo «PRODUZIONE — …?», il server o la connessione nel testo e il pulsante rosso (prima alcune, come EXPLAIN ANALYZE e l'analisi della memoria di Redis, non lo erano). Dove va riscritto un nome basta un passo solo, e con un nome diverso Skipper lo dice invece di non fare nulla. Chiedono conferma in produzione anche `daemon-reload` e **Nuova cartella** nei File; lo spostamento di file con nomi già presenti avvisa che il server è di produzione.
- **Password sudo**: le Procedure e i lotti di Claude Code la chiedono con lo stesso riquadro di Host, con **Ricorda per questo server** selezionata di partenza (nei lotti prima mancava).
- **Apri affiancato** sul server ha le stesse voci di «Fissa in alto»: anche Log, Tunnel, Timeline e API.
- **Soglie uguali ovunque**: Host, Questo Mac, Spazio su disco e la Dashboard colorano disco, carico e memoria con le stesse soglie delle notifiche; la memoria di Redis nella Panoramica di Redis diventa gialla oltre l'80%, come nella Dashboard (prima oltre l'85%).

### Corretto

- **Impaginazione in finestre strette**: i pulsanti non vanno più a capo (come «Aggiungi tunnel» nei Tunnel) e le icone non si rimpiccioliscono; l'intestazione di **Spazio su disco** va su due righe invece di spezzare le scritte; in Host la tabella dei **Servizi** scorre da sola in orizzontale invece di spostare tutta la pagina.
- **Pannelli dei widget sopra un'app a tutto schermo**: aperti mentre un'app è a tutto schermo (pulsante verde) restavano dietro e non si vedevano; ora compaiono sopra, anche negli Spazi a tutto schermo.
- **Widget della barra dei menu con un monitor esterno**: con una barra chiara su uno schermo e una scura sull'altro (un'app scura a tutto schermo sul monitor), i widget avevano il testo dello stesso colore su entrambe e su una non si leggevano. Ora restano a colori e su ogni barra compare la versione con il testo giusto (nero sulla chiara, bianco sulla scura).
- **Percorso dell'accesso degli agenti**: l'interfaccia indicava «Server → Aspetto e sicurezza», che non esiste; ora «Server → Agenti».
- **Nota segnata «Fatto» dal promemoria**: sembrava sparita, perché le note fatte escono dall'elenco. Ora un messaggio dice dove ritrovarla (Note → Completate) e l'elenco mostra quante note fatte sono nascoste.
- **Procedure con `production = "allow"`**: chiedono la conferma normale anche sui server di produzione, come descritto nel manuale; prima chiedevano comunque quella di produzione. Il registro produzione resta.
- **Connessioni SSH**: le connessioni ai server non usate da 10 minuti vengono chiuse; prima restavano aperte finché Skipper era acceso. Restano aperte quelle con qualcosa in corso (un tunnel con una connessione, un terminale, il pannello File); alla prossima operazione Skipper si ricollega da solo.
- **Risorse aperte due volte**: due richieste quasi contemporanee sulla stessa risorsa (per esempio un clic doppio) non aprono più due connessioni al database lasciandone una appesa.
- **Meno lavoro in background**: l'aggiornamento automatico delle query InfluxDB e il controllo dei file cambiati dall'agente si fermano mentre la scheda non è in vista; il thread della qualità della rete dorme mentre la funzione è spenta.
- **Vista affiancata**: trascinare il divisore non ridisegna più tutti i pannelli aperti a ogni movimento, il trascinamento è più fluido.

## [1.29.0] - 2026-11-21

### Aggiunto

- **Note**: nuovo strumento nella barra laterale per appunti, cose da fare e verbali di riunione, salvati su questo Mac. Ogni nota è una **Nota**, un **Da fare** o una **Riunione** (con data, partecipanti e un modello con ordine del giorno, decisioni e azioni), scritta in Markdown con anteprima affiancata, caselle `- [ ]` da spuntare con un clic, etichette e una puntina per tenerla in alto. Si salva da sola. Un **promemoria** manda una notifica del Mac all'ora scelta, con **Rimanda** e **Fatto**. Le note si cercano in ⌘K, si fissano e si affiancano come gli altri strumenti, e l'Assistente può crearle o aggiungerci testo («prendi nota…, ricordamelo domani alle 10»). Sono comprese nel backup. Vedi [Note](docs/manuale/0937-note.md).
- **Widget Claude nella barra dei menu**: quanto hai usato del tuo abbonamento Claude, letto da `/usage` di Claude Code (che deve essere installato e collegato sul Mac; nessuna richiesta al modello). Sessione di 5 ore e settimana come due pillole una sopra l'altra, verdi, arancioni o rosse; nel pannello piano, limiti con l'ora in cui si azzerano, l'attività di Claude Code su questo Mac e lo stato dei servizi Anthropic da status.claude.com. Oltre la soglia (80%) diventa rosso e arriva una notifica. Vedi [Il widget Claude](docs/manuale/14-impostazioni.md#il-widget-claude).
- **Fissati**: fino a 5 scorciatoie accanto ad **Affianca**, nell'intestazione in alto, alle cose che usi tutti i giorni, come i siti fissati del browser: una risorsa, uno strumento di un server («Initech · Terminale»), Questo Mac, una pagina web o uno strumento come Procedure. Si aggiungono con la puntina (in cima all'elenco c'è la pagina che hai davanti; tasto destro sulla puntina → **Fissa questa pagina** la fissa subito) o dal tasto destro nella barra laterale (**Fissa in alto**), si riordinano trascinandoli; un clic li apre, ⌘-clic li affianca a destra. Vedi [Fissati](docs/manuale/01-introduzione.md#fissati).
- **Backup e migrazione** (Impostazioni): tutto Skipper in un solo file cifrato con una passphrase, per passare a un nuovo Mac. Server, risorse, pagine web, Password, query salvate, API, bozze delle procedure, impostazioni e preferenze dell'interfaccia, con tutte le password e i token; senza storico. **Ripristina…** mostra cosa contiene e cosa manca sul nuovo Mac (per esempio i file delle chiavi SSH), poi sostituisce i dati e riavvia Skipper. Vedi [Backup e migrazione](docs/manuale/14-impostazioni.md#backup-e-migrazione).

## [1.28.0] - 2026-11-20

### Aggiunto

- **Tunnel verso i device del cliente**: nuovo strumento **Tunnel** del server per raggiungere i device della rete locale del cliente (desktop remoto, Node-RED, pannelli web di macchine e sensori) passando per la connessione SSH al server. Al posto di socat e di `tunnels.conf` sul server: per ogni device scegli indirizzo, porta e porta su questo computer, poi accendi il tunnel solo quando serve. Le pagine web si aprono nel browser o dentro Skipper, per il desktop remoto copi `127.0.0.1:porta` in Windows App. I tunnel accesi sono nella Panoramica del server, nel menu della barra dei menu (con **Spegni tutti i tunnel**) e in Impostazioni → Attività in background. L'elenco è condiviso con il team insieme al server. Vedi [Tunnel](docs/manuale/0955-tunnel.md).
- **Desktop remoto**: nuove risorse del server **Desktop remoto (RDP, Windows)** e **Schermo VNC** per vedere lo schermo di un PC, di un pannello operatore o del server stesso, passando per la connessione SSH al server senza accendere un tunnel. Gli schermi si vedono dentro Skipper, affiancabili: VNC con noVNC, il desktop remoto di Windows con il client di IronRDP, con accesso automatico anche con NLA. Lo schermo non viene mai deformato: **Adatta** lo mostra intero con le sue proporzioni e delle bande del colore del tema, le percentuali (50%–200%) lo ingrandiscono con lo scorrimento; il PC Windows tiene una risoluzione fissa (quella del Mac, o la misura della scheda a richiesta), così le sue finestre non si spostano. Mouse e tastiera attivi da subito, con **Solo visione** a richiesta, Ctrl+Alt+Canc, appunti, schermo intero. Per il desktop remoto c'è anche **Windows App**, con un file `.rdp` già compilato. Con i PC Windows i **file** passano nei due sensi: trascinali dal Finder sullo schermo (o **Invia file**) e incollali sul PC con Ctrl+V; copiali sul PC con Ctrl+C e **File dal PC** li salva in Download o nella cartella scelta. Una **guida passo passo** (pulsante **Guida** sopra ogni schermo, striscia alla prima apertura, Guida → Guide passo passo) spiega tutto. Nello strumento Tunnel, **Crea risorsa desktop** sui tunnel verso le porte 3389 e 5900. Vedi [Desktop remoto](docs/manuale/0956-desktop-remoto.md).

### Corretto

- **Vista affiancata**: un clic su un server nella barra laterale riapre l'ultima pagina che avevi aperto su quel server (per esempio il Terminale), come senza vista affiancata, invece di ripartire dalla Panoramica.

## [1.27.0] - 2026-11-19

### Modificato

- **Connector ora si chiama Skipper.** Dopo l'installazione in Applicazioni trovi **Skipper** accanto al vecchio **Connector**: apri Skipper e cestina Connector. Connessioni, password, impostazioni e widget restano tutti, perché sono salvati fuori dall'app. Al primo avvio Skipper ti ricorda di togliere Connector se lo trova ancora.
- **Nuova icona**: un timone con il prompt del terminale al centro, su fondo nero. Anche l'icona nella barra dei menu ora è un piccolo timone.

### Aggiunto

- **Widget della barra dei menu con grafici**: un clic su un widget apre sotto di esso un pannello con il grafico dell'ultima ora (1 minuto, 10 minuti o 1 ora, con i valori al passaggio del mouse) al posto del vecchio menu di testo. CPU: utente e sistema, ogni core, carico medio, da quanto è acceso il Mac e le app più pesanti. Memoria: pressione, swap e app. Rete: arrivo e uscita con i picchi e le interfacce. Disco: lettura, scrittura e una barra per volume. Si chiude cliccando altrove o con Esc.
- Pannello della **Memoria**: una barra divide la memoria in app, wired, compressa, file in cache e libera, come Monitoraggio Attività. Pannello del **Disco**: le app che leggono e scrivono di più, con la velocità di ciascuna.
- Pannello della **Rete**: le app che usano più rete, il router con il tempo di risposta (grafico dell'ultimo minuto) e l'IP pubblico, chiesto ad api.ipify.org al massimo ogni 5 minuti e solo a pannello aperto.
- In **Impostazioni → Barra dei menu**, **Prova** apre il pannello di un widget.
- Il pannello si apre allineato al widget come i menu della barra: dal suo bordo sinistro, o dal destro quando il widget è vicino al bordo dello schermo. Con due o più schermi si apre sullo schermo dove l'hai cliccato.
- Chiudendo il pannello con un secondo clic sul widget o con Esc torna davanti l'app che usavi, invece della finestra di Skipper. Esc chiude il pannello anche senza averci cliccato dentro.
- **Impostazioni → Attività in background**: in un posto solo tutto quello che Skipper fa da solo mentre è aperto (monitoraggio dei server, sincronizzazione del team, widget, avvisi delle connessioni, calendario delle manutenzioni, IP pubblico), con quanto spesso gira e cosa costa, e la possibilità di spegnerlo.
- **Qualità della rete** (da accendere in Attività in background): nel pannello Rete due righe di quadratini verdi, gialli e rossi, per l'ultima ora (un minuto ciascuno) e per le ultime 24 ore (mezz'ora ciascuno). Dicono se la rete ha rallentato e se il problema era il Wi-Fi o la linea Internet. Mentre la rete è lenta il widget Rete diventa arancione o rosso.
- La **sincronizzazione del team** si può rallentare (10 o 30 minuti) o fare solo all'avvio e a mano.
- L'**IP pubblico** del pannello Rete si può spegnere.
- **Impostazioni → Aggiornamenti**: la versione in uso, l'ultima ricerca con il risultato, **Cerca ora** e un interruttore per la ricerca automatica (all'avvio e ogni ora, non più legata alla sincronizzazione del team). Una versione nuova arriva anche come notifica quando la finestra è chiusa e viene scaricata da sola in Download, così installarla è immediato. Nella finestra dell'aggiornamento c'è anche **Salta questa versione**.

## [1.26.0] - 2026-11-19

### Aggiunto

- **Procedure fallite**: quando un'esecuzione fallisce, Claude Code del Mac analizza da solo il rapporto e l'output del passo fallito, senza eseguire nulla. Dice se basta riprovare, se vanno corretti i dati o la procedura, o se il problema è fuori (per esempio un pacchetto che il repository non trova), e cosa fare. Si spegne dall'ingranaggio delle Procedure.
- Nuovi pulsanti: **Analizza l'errore**; **Riprova**, che rilancia con gli stessi dati; **Indaga con Claude Code**, che apre un'indagine sul server con il rapporto (i comandi che scrivono li approvi tu).
- Il passo fallito mostra il codice di uscita, che compare anche nel rapporto.

### Corretto

- **Vista affiancata**: un clic su un server nella barra laterale (o dall'icona di monitoraggio) lo apre sul lato attivo, sulla panoramica, anche se è già aperto dall'altra parte. Prima portava il focus sull'altro lato. L'altro lato resta sulla stessa pagina dello stesso server, ma come seconda copia, quindi cartelle e terminali aperti lì ripartono da capo.
- **Procedure con la colonna centrale stretta**: il titolo resta visibile (accorciato) e i pulsanti vanno a capo invece di finire sopra il pannello dell'esecuzione.

## [1.25.3] - 2026-11-19

### Corretto

- **Clic in una pagina web affiancata**: ora il suo lato diventa davvero quello attivo (riga blu), su qualunque sito, così ⌘K, le scorciatoie e la barra laterale agiscono lì. Il clic lo rileva Connector stesso: prima il segnale partiva dalla pagina e i siti lo bloccavano.

## [1.25.2] - 2026-11-18

### Corretto

- **File trascinati dal Finder nella vista affiancata**: un file rilasciato in un pannello (File, Terminale, Testi) arriva solo lì; prima, sugli schermi Retina, veniva caricato anche nel pannello a sinistra.
- **Scorciatoie nella vista affiancata**: agiscono solo nel pannello in cui stai lavorando (quello col focus, altrimenti il lato attivo con la riga blu). Con Testi da una parte, <kbd>⌘</kbd> <kbd>S</kbd> nell'editor dall'altra salvava il testo di Testi invece del file, e <kbd>⌘</kbd> <kbd>W</kbd> nel Terminale chiudeva anche il testo attivo. Anche <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>F</kbd> (editor a tutto schermo) non allarga più tutti gli editor aperti, <kbd>⌘</kbd> <kbd>[</kbd> / <kbd>]</kbd> non torna indietro in due SQL insieme e <kbd>⌘</kbd> <kbd>F</kbd> in Redis cerca nel pannello giusto.
- **Stessa risorsa SFTP sui due lati**: il Terminale della copia di destra apre sessioni sue invece di agganciarsi a quelle di sinistra (le due finestre si specchiavano) e non sovrascrive più le schede salvate.
- **Trascinamenti nella vista affiancata**: una richiesta API rilasciata sull'albero dell'altro pannello non finisce più nella radice del proprio albero, e un file del pannello File del Terminale rilasciato sul terminale dell'altro lato non dà più «Il terminale non è aperto»: il rilascio fuori dal proprio pannello è ignorato.
- **Pagine web affiancate**: i suggerimenti dell'editor (completamento SQL) non finiscono più sotto la pagina, e il menu «Colonne» di una tabella non la oscura più (si chiude anche cliccando nella pagina).
- **Zoom dell'app**: dopo un pizzico lo zoom applicato è quello salvato, e le pagine web non restano più qualche pixel fuori posto fino al riavvio.
- **File trascinati su una pagina web**: un file dal Finder (o dai File di Connector) rilasciato su una pagina arriva al sito, come in Safari (per esempio un allegato in Gmail); prima andava perso.
- **Eliminare una pagina web aperta**: non ne resta più una copia nascosta che continua a mandare notifiche.
- **Clic in una pagina web affiancata**: il suo lato diventa quello attivo (riga blu), così ⌘K e la barra laterale agiscono lì.
- **Stesso server sui due lati, chiamate API**: una modifica fatta su un lato arriva subito all'altro, che non la cancella più salvando sopra la sua copia vecchia.
- **Stessa risorsa sui due lati, Influx e MQTT**: in Influx si ricorda la query del lato sinistro (prima quella dell'ultimo lato toccato); in MQTT un argomento attivato o tolto su un lato si aggiorna anche nell'altro.
- **Procedure di Claude Code con una pagina web a destra**: la pagina si restringe accanto al pannello invece di sparire.
- **Messaggi con una pagina web a destra**: avvisi, errori, avanzamento dei lavori e l'indicatore della modalità Brave si spostano in basso a sinistra quando in basso a destra c'è una pagina web, invece di restarle sotto senza vedersi.
- **Tasti dentro una pagina web**: mentre scrivi in un campo del sito ⌘B e ⌘K restano al sito (in Gmail ⌘B fa il grassetto invece di chiudere la barra laterale); funzionano anche ⌃Tab, ⌘⌥←/→, ⌘, e F1, che prima con il cursore nella pagina non facevano niente.
- **Stesso repository git in due pannelli**: dopo un commit il messaggio sparisce anche dall'altro pannello, invece di ricomparire alla prima modifica.
- **Stessa tabella sui due lati**: nascondere una colonna da una parte non cancella più il filtro ricordato dall'altra, e viceversa.
- **Pagina web coperta da un dialogo o da un menu**: le sue notifiche hanno di nuovo il pallino rosso, come quelle del Mac.
- **Trascinare una tabella con la stessa connessione sui due lati**: si evidenzia solo la tabella sotto il puntatore, non anche quella con lo stesso nome nell'altro pannello.
- **Una linguetta di destra aperta a sinistra** (pagina web, Questo Mac, strumento): ora si sposta. La sua linguetta sparisce da destra invece di restare nascosta e ricomparire da sola quando cambi la pagina a sinistra.
- **Pagina web accanto a un pannello largo** (chat, procedure): la pagina si restringe finché le restano almeno 120 px; se si nasconde, al suo posto c'è un avviso che spiega perché, invece di un riquadro vuoto.

## [1.25.1] - 2026-11-18

### Corretto

- **File in un pannello stretto** (per esempio nella vista affiancata): la barra va a capo invece di uscire dal pannello. Il percorso resta nella prima riga, con la cartella corrente sempre leggibile; filtro, file nascosti, aggiorna, carica e scarica passano sotto (Carica e Scarica solo con l'icona).

## [1.25.0] - 2026-11-18

### Aggiunto

- **Dividi a griglia, in Testi e nel Terminale**: **Dividi** apre una piccola tabella in cui scegli righe e colonne passando col mouse, fino a 3 × 3 (tre testi affiancati, quattro terminali in 2 × 2…). Ogni linea tra i pannelli si trascina e col doppio clic torna a parti uguali; le proporzioni si ricordano. Nel Terminale i pannelli in più prendono le schede non in vista o aprono terminali nuovi; in Testi mostrano lo stesso testo, con un cursore ciascuno. <kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> per uno, due o tre pannelli affiancati, anche nel Terminale. Sostituisce il pulsante che girava i due pannelli. Col tasto destro su una scheda, **Apri a destra**, **Apri sotto** e **Nel pannello** la mandano subito in un altro pannello. Vedi [Terminale](docs/manuale/092-terminale.md) e [Testi](docs/manuale/093-questo-mac.md#testi).
- **Testi, tasto destro sulla scheda**: Salva, Salva con nome, **Duplica**, Apri a destra / sotto, Nel pannello, Apri il terminale nella sua cartella, Mostra nei File, Copia il percorso, **Ricarica dal disco**, Chiudi, **Chiudi le altre** (che torna anche a un solo pannello), **Chiudi quelle a destra** (una sola conferma per i testi non salvati) e Riapri l'ultimo chiuso. Vedi [Testi](docs/manuale/093-questo-mac.md#testi).

### Corretto

- **Pagine web nella vista affiancata**: aprendo un menu col tasto destro (o la tabella di Dividi, la scelta di Affianca, i menu della griglia dati e della cronologia git) dall'altra parte della finestra, la pagina web non si oscura più: sparisce solo se il menu le finisce sopra. Un clic nella pagina chiude il menu.

## [1.24.0] - 2026-11-18

### Aggiunto

- **Barra laterale in ordine a piacere**: le voci in cima (Home, Questo Mac, Dashboard, Password…) e le cartelle (Più server, Confronti e copie, Produzione, Pagine web) si riordinano trascinandole: una linea azzurra mostra dove finiranno. Uno strumento esce da una cartella (per esempio Procedure tra le voci in cima) o ci entra, anche lasciandolo sul nome della cartella; tenuto fermo sul nome di una cartella chiusa, la apre. Col tasto destro, **Ripristina l'ordine predefinito**. Vedi [La finestra](docs/manuale/01-introduzione.md#la-finestra).
- **Procedure, passi sempre eseguiti**: un passo con `always = true` (`format = 3`) gira anche dopo un passo fallito, una conferma annullata o **Ferma**, per rimettere le cose come stavano (riaccendere i container spenti, togliere un file temporaneo). È segnato **sempre** nell'elenco, nell'anteprima e nel rapporto; le procedure che lo usano non si riprendono dal passo fallito ma si rilanciano da capo. Vedi [Passi sempre eseguiti](docs/manuale/0925-procedure.md#passi-sempre-eseguiti).
- **Linguette nella vista affiancata**: il lato destro tiene aperte più pagine (server, Questo Mac, pagine web, strumenti), una visibile alla volta, come le finestre di tmux. Le linguette stanno in fondo al lato destro: **Affianca** e il **+** aggiungono una linguetta, un clic o <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>←</kbd>/<kbd>→</kbd> cambiano pagina al volo, e il lato sinistro resta com'è. Le linguette si riordinano trascinandole. Le pagine restano vive in sottofondo e le linguette si riaprono al riavvio. Vedi [Linguette del lato destro](docs/manuale/01-introduzione.md#linguette-del-lato-destro).

### Modificato

- **Clic su un server nella barra laterale**: torna all'ultima pagina aperta su quel server (Terminale, File, una risorsa…) invece che alla Panoramica, anche dopo un riavvio. Un secondo clic sul server già davanti porta alla Panoramica. ⌘K e la Home fanno lo stesso con i server senza risorsa predefinita. Vedi [Panoramica e barra del server](docs/manuale/02-connessioni.md#panoramica-e-barra-del-server).

## [1.23.0] - 2026-11-18

### Aggiunto

- **Affianca un po' di tutto**: nell'elenco di **Affianca** ogni server ha le voci Terminale, File, Host, Docker e Panoramica, per aprirlo già lì (due terminali o due File di server diversi uno accanto all'altro); lo stesso server si può affiancare una seconda volta, con un terminale indipendente; Procedure, Dashboard, Query e Comandi su più server, Registro produzione, Confronti, Profili di copia, Password e Guida si affiancano come i server (anche da sinistra, con **Affianca** nella loro barra). Tasto destro **Apri affiancato** anche su server (con le sezioni) e strumenti, ⌘K **Affianca …**. Vedi [Vista affiancata](docs/manuale/01-introduzione.md#vista-affiancata).
- **Lato attivo** nella vista affiancata: il lato cliccato per ultimo (linea blu in alto) riceve i clic della barra laterale, la palette e i link; quello che è già aperto su un lato rende attivo quel lato invece di scambiare i due pannelli.
- **Procedure in cartelle**: le procedure condivise si vedono ad albero con le cartelle del repository, anche su più livelli (per esempio `app/utenti/`). Si spostano trascinandole su una cartella o col tasto destro **Sposta in…** (con **Nuova cartella…**); lo spostamento è un `git mv` da pubblicare. Il **+** e **Condividi** di una bozza chiedono la cartella, proponendone una. Vedi [Cartelle](docs/manuale/0925-procedure.md#cartelle).

### Modificato

- **Procedure**: la sezione «Repository» si chiama **Condivise** e il pulsante «Nel repository» di una bozza **Condividi**; il pannello Git si apre col pulsante del branch, come nei File, e le impostazioni del repository hanno l'ingranaggio delle impostazioni di Connector.
- **Vista affiancata**: cliccando nella barra laterale quello che sta a destra non si scambiano più i due lati; diventa attivo quel lato.

### Corretto

- **Procedure, intestazione**: pulsanti della stessa altezza e branch su una riga sua, che si accorcia con «…» invece di spingere l'ingranaggio fuori dal pannello.

## [1.22.0] - 2026-11-18

### Aggiunto

- **Procedure con Claude Code del Mac**: in **Esegui…** l'interruttore **Usa Claude Code del Mac** (spento di partenza) sostituisce il modulo con una richiesta e dei file (Excel, CSV, PDF, immagini, trascinabili dal Finder). Claude Code parte nel terminale di Questo Mac, vede le procedure del repository e i valori ammessi sul server, controlla i dati a vuoto e chiede nel terminale quello che non è chiaro; poi Connector mostra il **lotto** da approvare una sola volta e lo esegue in ordine. Le password le genera Connector e restano nei **Messaggi da inviare**, mai salvati né mostrati a Claude. Vedi [Con Claude Code del Mac](docs/manuale/0925-procedure.md#con-claude-code-del-mac).
- **Procedure, passi e sorgenti API**: `kind = "api"` chiama l'API dell'applicazione dal server, attraverso SSH, con il token letto dal `.env` (`kind = "env"`), corpo JSON con i tipi dei valori, attesa e nuovo tentativo sui 429, filtri `url` e `pairs`, menu con `choice_value`/`choice_label`. Token e password restano fuori da comandi, indirizzi, storico e registro. I file con queste novità hanno `format = 2`. Vedi [Il file della procedura](docs/manuale/0925-procedure.md#il-file-della-procedura).
- **Procedure, Prova senza scrivere**: accanto a **Esegui**, controlla dati e condizioni ed esegue solo i passi di sola lettura iniziali (per esempio il controllo a vuoto dell'API), mostrando l'esito e i passi che resterebbero da fare; sul server non cambia nulla. Vedi [Eseguire](docs/manuale/0925-procedure.md#eseguire).
- **Procedure con l'API**: una procedura può creare oggetti dell'applicazione (per esempio una macchina) con la sua API, con controllo a vuoto prima di scrivere. Vedi [Esempio: creare un utente via API](docs/manuale/0925-procedure.md#esempio-creare-un-utente-via-api).
- **Procedure, scelta del server con ricerca**: nel pannello Esegui il menu dei server si filtra scrivendo nome, cliente o tag, con frecce e Invio. Vedi [Eseguire](docs/manuale/0925-procedure.md#eseguire).

### Corretto

- **Procedure, branch del repository**: cambiando il branch nelle impostazioni la copia locale già scaricata passa davvero a quel branch; prima restava sul precedente (in alto si vedeva ancora `main`).
- **Dashboard e monitor su SinLog v6 (PostgreSQL)**: code in attesa e job falliti ora si leggono dallo schema `public`; prima si cercavano in uno schema col nome del database e i numeri restavano vuoti.

### Modificato

- **Nuovo utente** usa l'API dell'applicazione invece dei comandi artisan; un utente già esistente si riconosce nel controllo a vuoto, come un'email già usata da un altro utente.

## [1.21.1] - 2026-11-17

### Aggiunto

- **tmux, nome della sessione**: **Nuovo terminale in tmux con nome…** apre una scheda in una sessione col nome che scegli (o propone di agganciarla, se esiste già), con le stesse impostazioni automatiche delle sessioni di Connector; **Rinomina la sessione…**, nel menu **tmux** e col tasto destro su un terminale in tmux, rinomina la sessione sul server e la scheda la segue. Vedi [tmux](docs/manuale/092-terminale.md#tmux).

- **Git, Aggiungi a Git**: col tasto destro su un file Untracked lo aggiunge a git senza metterlo in stage (`git add -N`, come «Add to VCS» di JetBrains): passa in Changes con la A verde ed entra nel commit come gli altri. **Togli da Git** lo riporta tra gli Untracked. Vedi [Git](docs/manuale/099-git.md#changes).

### Corretto

- **Pagine web, file scaricati**: il nome del file compare nella barra della pagina (con la rotellina mentre scarica) e un clic lo mostra nel Finder. Prima l'unico avviso restava sotto la pagina e sembrava che **Scarica** (per esempio un'immagine nella chat di Tasks) non facesse nulla; il file finisce sempre in **Download**. Vedi [Pagine web](docs/manuale/0935-pagine-web.md).

- **Ripristino e dump PostgreSQL/MySQL**: se `psql`, `pg_dump`, `mysql` o `mysqldump` non sono nel PATH del server si cercano anche in `/usr/lib/postgresql/N/bin` e `/usr/pgsql-N/bin` (la versione più recente) e in `/usr/local/mysql/bin`; se mancano davvero, invece di «sh: exec: psql: not found» l'errore dice di installare il client o di indicare il container Docker. Vedi [Ripristinare un dump](docs/manuale/08-backup-e-trasferimenti.md#ripristinare-un-dump).

- Testata di un server e di Questo Mac allineata alla barra delle schede: la ✕ della vista affiancata e i pulsanti a destra (Server, Affianca) finiscono allo stesso margine del «?» sottostante.

## [1.21.0] - 2026-11-17

### Aggiunto

- **Git, da un file all'altro**: nel diff di Changes e della History le frecce **← →** passano al file precedente o successivo (con «file N/M»), e **↓** dopo l'ultima modifica apre il file successivo alla prima modifica (**↑** prima della prima apre il precedente all'ultima), così si scorrono tutte le modifiche di seguito. In Changes **↑ ↓** da tastiera cambiano file e **Invio** lo apre nell'editor. Vedi [Git](docs/manuale/099-git.md#changes).
- **Spazio su disco → Cosa si può liberare** guarda la cartella aperta: mostra quello che sta dentro (o la contiene), con il percorso cliccabile anche in questa scheda, e nella cartella cerca anche `target/` di Cargo, `node_modules`, log ruotati vecchi e log oltre 500 MB, sui server come sul Mac. Alla radice del disco si vede tutto, come prima. Vedi [Cosa si può liberare](docs/manuale/096-spazio-disco.md#cosa-si-puo-liberare).
- **Limiti di banda** nei Blocchi di Questo Mac → Connessioni: download e upload massimi verso un host, un indirizzo o una rete (dummynet di macOS), anche dal tasto destro su una connessione; condivisi da tutte le app, applicati e tolti come i blocchi e ricaricati dopo il riavvio con «Mantieni dopo il riavvio». Vedi [Blocchi](docs/manuale/093-questo-mac.md#blocchi).
- **Blocchi** in Questo Mac → Connessioni: host, indirizzi, reti e porte in entrata bloccati con pf, il firewall di macOS (per tutto il Mac), e connessioni in entrata bloccate per una singola app con il firewall delle applicazioni. Regole anche dal tasto destro su una connessione; si applicano con la password dell'amministratore, mai salvata. Interruttore d'emergenza «Disattiva tutto», «Riapplica» (nomi risolti di nuovo, pf riacceso se un altro programma l'ha spento), «Verifica», «Mantieni dopo il riavvio» (servizio di sistema facoltativo) e «Rimuovi tutto»; questo Mac, NetBird e i server DNS non si possono bloccare e i blocchi che interromperebbero NetBird, SSH o la VPN chiedono conferma. `/etc/pf.conf` non viene toccato. Vedi [Blocchi](docs/manuale/093-questo-mac.md#blocchi).
- **Connessioni** in Questo Mac: con chi parlano le app del Mac, come il monitor di Little Snitch (solo lettura). Per ogni app le connessioni in uscita, in entrata e le porte in ascolto, con host (DNS inverso del sistema), porta, protocollo, interfaccia (NetBird segnato), velocità e byte; filtri, ricerca e «Solo nuove». Lo **Storico** tiene ogni destinazione per 30 giorni. Gli avvisi, spenti di partenza, notificano dopo 24 ore di apprendimento un servizio mai contattato da un'app, una porta nuova in ascolto o una connessione da internet, e si silenziano per app. Vedi [Connessioni](docs/manuale/093-questo-mac.md#connessioni).
- **Widget nella barra dei menu**: accanto all'icona di Connector, a scelta, CPU, memoria, rete, disco e batteria del Mac. Per ognuno si sceglie se mostrare il grafico, il nome e il valore, scritti in piccolo su due righe per occupare poco spazio; i grafici sono a colori, più chiari sulla barra scura e più intensi su quella chiara (o in bianco e nero), con un chip per la memoria e due frecce che si accendono col traffico per la rete, e il testo segue subito la barra quando diventa chiara o scura; diventa rosso oltre una soglia e ha un menu con i dettagli che si aggiornano dal vivo: le app che usano più CPU o memoria, pressione e swap, gli indirizzi delle interfacce (NetBird compreso), lo spazio dei volumi, l'autonomia della batteria. Si scelgono, si ordinano e si regolano in **Impostazioni → Barra dei menu**; i numeri sono letti dal sistema senza lanciare comandi e con lo schermo bloccato si fermano. I colori sono automatici o scelti per una barra chiara o scura. Le Impostazioni dicono se un widget non si è potuto creare e dove macOS ha messo ciascuno, per capire quando uno è nascosto (per esempio dietro la tacca della fotocamera). Vedi [Barra dei menu](docs/manuale/14-impostazioni.md#barra-dei-menu).

### Modificato

- **Colori dei file in Git** come negli IDE JetBrains, sulla lettera e sul nome: verdi i nuovi, blu i modificati (prima arancione), rossi gli Untracked (prima verdi), eliminati e in conflitto. Anche nei file di un commit della History.

### Corretto

- **Pannello Git stretto**: le etichette della barra del diff andavano a capo su più righe e schiacciavano i pulsanti, e nella testata Pull/Rebase e Push spingevano la ✕ di chiusura fuori dal pannello; ora restano le icone e i numeri (il suggerimento dice cosa sono) e le etichette tornano quando c'è spazio.
- **Pannello Git nei File**: i tasti premuti nel pannello (↑ ↓, Invio, Canc, ⌘A…) arrivavano anche all'elenco dei File sotto, che scorreva o poteva agire sui file selezionati lì.
- **Dump e ripristino PostgreSQL** con le connessioni senza database indicato: fallivano con «database non specificato»; ora usano il database a cui la connessione è collegata.

## [1.20.0] - 2026-11-16

### Aggiunto

- **Procedure**: operazioni standard sui server scritte una volta in un repository git condiviso (la cartella `procedure/`) ed eseguite da Connector passo per passo, con modulo dei dati riempito dal server, controlli prima di partire, passi sudo e artisan, output dal vivo, ripresa dal passo fallito, storico e rapporto. Le password generate passano solo sullo standard input e compaiono soltanto nel testo finale, mai salvato. Si modificano nell'app e si pubblicano dal pannello Git. Vedi [Procedure](docs/manuale/0925-procedure.md).
- **Nuovo utente**: la prima procedura crea un utente nell'applicazione con i suoi ruoli, controlla prima i dati senza scrivere e prepara il testo con le credenziali per il cliente. Vedi [Esempio: creare un utente via API](docs/manuale/0925-procedure.md#esempio-creare-un-utente-via-api).
- **Google Chat**: allarmi del monitoraggio, modalità brave e manutenzioni anche nello spazio di Google Chat di ogni workspace (o in uno predefinito), con un webhook per spazio; come ntfy, pubblica un solo Mac del team. Vedi [Google Chat](docs/manuale/11-multi-cliente.md#google-chat).
- **Manutenzioni nel calendario**: con un calendario condiviso delle manutenzioni, una manutenzione messa in Connector diventa l'evento «🔧 [Server] nota», e un evento con «[Server]» nel titolo mette il server in manutenzione per quell'ora, anche sui Mac dei colleghi. Vedi [Manutenzione dal calendario](docs/manuale/11-multi-cliente.md#manutenzione-dal-calendario).
- **Interventi nel calendario**: alla revoca o scadenza di sudo senza password, l'intervento diventa un evento con la durata reale, il riassunto dell'agente e i comandi. Vedi [Interventi nel calendario](docs/manuale/103-agenti.md#interventi-nel-calendario).
- **Oggi nella Home**: i prossimi impegni della giornata da Google Calendar, con Partecipa per Meet e i server nominati nel titolo. Vedi [Home](docs/manuale/01-introduzione.md#home).
- **Indagine da Gmail**: in Nuova indagine, **Da Gmail…** cerca nella posta del tuo account Google (sintassi di Gmail) e con un clic riempie titolo, messaggi del thread (senza le parti citate) e screenshot allegati; il server è proposto in base al dominio del cliente e l'indagine ricorda il thread (**Apri in Gmail**). L'account si collega una volta in **Impostazioni → Google**, solo in lettura e solo su questo Mac. Vedi [Da Gmail](docs/manuale/103-agenti.md#da-gmail).

### Modificato

- **Testi**: le schede dei documenti aperti si riordinano trascinandole, come nel terminale; nella vista affiancata stretta i pulsanti mostrano solo l'icona, così le schede restano visibili. Vedi [Testi](docs/manuale/093-questo-mac.md#testi).
- **Affianca**: con i due lati già affiancati, un clic su una delle dimensioni (1/3 · 2/3, ½ · ½, 2/3 · 1/3) le applica subito, e riaprendo Affianca la dimensione scelta resta evidenziata (anche quando la finestra stretta l'ha dovuta adattare) finché non sposti la barra. Vedi [Vista affiancata](docs/manuale/01-introduzione.md#vista-affiancata).
- **I Runbook diventano Procedure**: i runbook salvati si ritrovano come bozze di procedura, da pubblicare nel repository per condividerli. Vedi [Dai Runbook alle Procedure](docs/manuale/0925-procedure.md#dai-runbook-alle-procedure).


## [1.19.2] - 2026-11-16

### Aggiunto

- **Workspace che si chiudono**: un clic sul nome di un workspace nella barra laterale lo chiude o lo riapre, e la scelta resta. Da chiuso mostra il numero di server, la fiamma se su uno è attivo sudo senza password e l'avviso del monitor; la ricerca e il trascinamento dei dati lo riaprono. Vedi [Server e risorse](docs/manuale/02-connessioni.md).

### Modificato

- **Finestra Brave**: solo sudo senza password. Claude Code del Mac si avvia dal menu **Agente** del Terminale. Vedi [Modalità brave](docs/manuale/103-agenti.md#modalita-brave).
- **Rapporto d'intervento nelle indagini**: si apre accanto all'**Esito** di un'indagine (e Connector lo propone ancora dopo una revoca). Vedi [Rapporto d'intervento](docs/manuale/103-agenti.md#rapporto-d-intervento).
- **Menu Agente**: in cima **Claude Code del Mac** (Su questo Mac), poi gli agenti installati sul server; lo stesso ordine nella scelta dell'agente di Nuova indagine. Vedi [Avviare un agente](docs/manuale/103-agenti.md#avviare-un-agente).

## [1.19.1] - 2026-11-16

### Aggiunto

- **Affianca: dimensioni di partenza**: in cima all'elenco di **Affianca** scegli come dividere la finestra fra i due lati, **1/3 · 2/3**, **½ · ½** o **2/3 · 1/3**, con un clic o con Tab. La scelta resta salvata e vale anche affiancando dal tasto destro o da ⌘K. Vedi [Vista affiancata](docs/manuale/01-introduzione.md#vista-affiancata).

### Modificato

- **Pagine web e tema scuro**: ogni pagina web riceve il tema di Connector (Chiaro, Scuro o Sistema), anche quelle aperte dopo averlo cambiato, e i siti con un tema scuro lo seguono. I siti che non hanno un tema scuro restano chiari. Vedi [Pagine web](docs/manuale/0935-pagine-web.md#usare-una-pagina).

## [1.19.0] - 2026-11-16

### Aggiunto

- **Password**: un gestore di password dentro Connector, come quello di Chrome, protetto da **Touch ID**. Nella nuova vista **Password** (barra laterale e ⌘K) tieni gli accessi ai siti e qualsiasi altra credenziale (pannelli, VPN, portali dei clienti), con utente, password, note cifrate e un generatore di password. Mostrare, copiare o compilare chiede Touch ID, poi le password restano sbloccate per qualche minuto e si richiudono quando blocchi lo schermo; una password copiata sparisce dagli appunti dopo 30 secondi. Nelle **pagine web**, quando accedi a un sito, compare **Salvare la password?**; tornando sul modulo di accesso la chiave 🔑 nella barra della pagina si accende e compila utente e password, anche negli accessi in due passaggi come quello di Google. **Importa CSV** porta dentro le password esportate da Chrome, Safari o Firefox. Le password restano solo su questo Mac, nella cassaforte cifrata, fuori dall'archivio del team e dall'Assistente. Vedi [Password](docs/manuale/0936-password.md).

## [1.18.0] - 2026-11-16

### Aggiunto

- **In corso: tutte le cose aperte nella Home**: una card per ogni server, per Questo Mac e per le pagine web, con in alto quella usata per ultima. Dentro ci sono le risorse e gli strumenti aperti e le loro schede: query e tabelle, terminali, testi, il file aperto nell'editor. Un clic porta dritto alla scheda, anche nella vista affiancata. Un pallino dice se qualcosa è in corso (comando nel terminale, query), se un terminale ha finito e non l'hai guardato, se ci sono modifiche non salvate. Le stesse voci sono in ⌘K, nella nuova sezione **Aperte**. Con **⌃Tab** si passa dall'una all'altra come con ⌘Tab tra le app: tieni premuto ⌃, Tab per scorrere, rilascia per andarci; un ⌃Tab veloce torna a quella di prima. Vedi [Le cose aperte](docs/manuale/01-introduzione.md#le-cose-aperte).

## [1.17.1] - 2026-11-16

### Corretto

- **Pagine web: i link che aprono una nuova finestra funzionano**, come «Accedi» di Google: prima il clic non faceva nulla. Ora la pagina di accesso dello stesso sito (`accounts.google.com`…) si apre nella pagina; gli altri link in una nuova finestra vanno ancora nel browser.
- **Pagine web: le pagine dello stesso sito condividono l'accesso**: Google Chat restava sulla pagina pubblicitaria di Workspace perché non vedeva l'accesso fatto nella pagina di Gmail. Ora le pagine di uno stesso sito (`mail.google.com`, `chat.google.com`…) usano gli stessi cookie, mentre siti diversi restano separati. Dopo l'aggiornamento bisogna rifare l'accesso una volta in ogni sito. Vedi [Pagine web](docs/manuale/0935-pagine-web.md#memoria-e-collegamento).
- **Pagine web: Gmail e Google Chat funzionano**: prima dicevano che il browser non era supportato. Ora le pagine si presentano come il Safari del Mac, che usa lo stesso motore. Vale per le pagine aperte dopo l'aggiornamento: riavvia Connector. Vedi [Pagine web](docs/manuale/0935-pagine-web.md#cosa-non-funziona-come-nel-browser).
- **File dal Finder di nuovo caricati col trascinamento**: dopo aver aperto una pagina web, i file trascinati in File, nel Terminale, in Testi o in Nuova indagine non arrivavano più, perché la pagina nascosta restava sopra la finestra e se li prendeva. Ora una pagina nascosta esce dalla finestra. Corretto anche il punto del rilascio, che finiva circa una riga più in basso del cursore: i file vanno nella cartella sotto il cursore e non in quella della riga dopo.
- **File: eliminando il file aperto si chiude la sua anteprima**, anche quando si elimina la cartella che lo contiene; prima restava aperta su un file che non c'era più.
- **File: l'anteprima segue il file spostato o rinominato** (anche quando si sposta o rinomina la cartella che lo contiene). Se ci sono modifiche non salvate l'anteprima resta com'è e compare un avviso, così le modifiche non vanno perse.

## [1.17.0] - 2026-11-15

### Aggiunto

- **Pagine web**: i siti che usi tutti i giorni (Tasks, ntfy…) dentro Connector, nella nuova cartella **Pagine web** della barra laterale o da ⌘K. Una pagina si apre al posto del server o si affianca a un server, a Questo Mac o a un'altra pagina, e resta collegata tra un avvio e l'altro. Ha Indietro, Avanti, Ricarica, lo zoom e **Apri nel browser**; ⌘K e ⌘J funzionano anche con il cursore dentro la pagina. Nella barra laterale compare il numero di messaggi da leggere, quando il sito lo scrive nel titolo. Un sito non può usare le funzioni di Connector. Le pagine mostrano l'icona del sito. Le notifiche del sito (ntfy…) arrivano come notifiche del Mac e come numero rosso accanto alla pagina; con **Aprila all'avvio di Connector** la pagina si apre nascosta all'avvio, così le notifiche arrivano anche senza aprirla. Vedi [Pagine web](docs/manuale/0935-pagine-web.md).

### Modificato

- **Testi: il nome della scheda dalla prima riga**, come in Sublime Text: un testo non salvato si chiama «Senza titolo» finché è vuoto, poi prende il nome dalla sua prima riga (se la prima riga è vuota resta «Senza titolo»). Lo stesso nome compare in ⌘P ed è quello proposto quando lo salvi. Vedi [Testi](docs/manuale/093-questo-mac.md#testi).

### Corretto

- **Terminale: le schede non finiscono più sotto i pulsanti** quando la finestra è stretta: se le schede non stanno accanto ai pulsanti (main, Dividi, tmux…), sono i pulsanti ad andare sulla riga sotto.
- **Git con la colonna stretta**: il nome del branch resta visibile (si accorcia l'upstream), i pulsanti Pull, Push, Aggiorna e Chiudi non escono più a destra, e i titoli delle sezioni (Changes, Untracked…) si accorciano con «…» invece di andare a capo. Le intestazioni delle sezioni non coprono più la maniglia per ridimensionare la colonna.

## [1.16.0] - 2026-11-14

### Aggiunto

- **Questo Mac come un server**: le schede (File, Terminale, Testi, Host, Docker, API) hanno le icone e l'ordine di partenza degli strumenti dei server e si riordinano trascinandole. L'ordine è uno solo per Questo Mac e tutti i server (tasto destro → **Ripristina l'ordine predefinito**). **Disco** e **CPU e memoria** passano dentro **Host**, come sui server: si aprono in basso dalle tessere, o da ⌘K. Vedi [Questo Mac](docs/manuale/093-questo-mac.md).
- **Questo Mac: Host, Docker e API**: tre nuove schede con gli strumenti dei server. **Host** mostra uptime, carico, memoria, swap e dischi del Mac, i grafici dal vivo e i servizi di Homebrew (Avvia, Ferma, Riavvia). **Docker** gestisce i container di Docker Desktop o OrbStack come sui server: log, statistiche, azioni, shell, immagini, volumi e pulizia. **API** fa le chiamate HTTP dal Mac (`localhost`, ambienti di sviluppo), con controllo di salute. Si aprono anche da ⌘K. Vedi [Questo Mac](docs/manuale/093-questo-mac.md#host).
- **Affianca con Questo Mac**: il Mac si mette a destra di un server (**Affianca** → **Questo Mac**, tasto destro su Questo Mac → **Apri affiancato**, o ⌘K), e da Questo Mac si affianca un server o una risorsa con il nuovo pulsante **Affianca**. Un clic su quello di destra scambia i lati; terminali, file e testi del Mac restano aperti. Vedi [Affiancare il Mac a un server](docs/manuale/093-questo-mac.md#affiancare-il-mac-a-un-server).
- **Terminale: velocità della rotellina**: in Impostazioni → Terminale si sceglie quanto scorre il terminale con la rotellina o il trackpad (Normale, 1,5×, 2×, 3×; 1,5× di partenza, prima era più lento). Vale subito, anche in tmux, Claude Code, less e vim. Vedi [Impostazioni → Terminale](docs/manuale/14-impostazioni.md#terminale).

### Modificato

- **⌘J apre la chat dell'Assistente ovunque**, anche in Testi, nell'editor dei file e delle query, nella griglia dei dati e nel terminale. Negli editor «unisci righe» passa a ⌃J. Vedi [Chat](docs/manuale/104-assistente.md#chat).

### Corretto

- **Assistente: Claude Code trovato anche se il PATH sta in `~/.zshrc`**: sui Mac dove `claude` è in `~/.local/bin`, `~/.claude/local`, npm, nvm, bun o volta (o il suo PATH è solo in `~/.zshrc`) la chat si chiudeva con «exec: claude: not found». Ora Connector lo cerca anche lì e, se non c'è davvero, lo dice chiaramente. Vedi [Requisiti](docs/manuale/104-assistente.md#requisiti).

## [1.15.0] - 2026-11-13

### Aggiunto

- **Impostazioni riordinate**: una colonna di riquadri raggruppati per argomento (Aspetto, Editor e tabelle, Avvio, Terminale, Notifiche, Rete, Sicurezza, Assistente) con un indice a sinistra che porta alla sezione e la evidenzia mentre scorri; l'indice si allarga trascinandolo, e in una finestra stretta diventa una riga di pulsanti in alto. Tutti i riquadri hanno la stessa intestazione, con icona e guida. Vedi [Impostazioni](docs/manuale/14-impostazioni.md).
- **Server: strumenti riordinabili**: File, Terminale, Host, Log, Docker, Timeline e API nella barra del server si spostano trascinandoli; l'ordine vale per tutti i server (tasto destro → **Ripristina l'ordine predefinito**). Vedi [La finestra](docs/manuale/01-introduzione.md#la-finestra).
- **Affianca con ricerca**: il pulsante **Affianca** apre un elenco con una casella di ricerca: scrivi qualche lettera del nome della risorsa, del server o del workspace, ↑↓ e Invio per aprirla a destra. Vedi [Vista affiancata](docs/manuale/01-introduzione.md#vista-affiancata).
- **Terminale: Claude Code con pallino e notifiche**: il pallino della scheda pulsa per tutto il tempo in cui Claude Code lavora (anche quando pensa senza scrivere) e, quando si ferma perché ha finito o aspetta una risposta, diventa azzurro e arriva la notifica del Mac con l'argomento della conversazione, anche dentro tmux e senza configurare niente sul server. Connector lo capisce dal titolo che Claude Code manda al terminale (e dall'avanzamento OSC 9;4 degli altri programmi). Vedi [Più terminali](docs/manuale/092-terminale.md#piu-terminali-due-alla-volta).
- **tmux: la scheda ha il nome della sessione**: agganciando una sessione creata a mano la scheda prende il suo nome e lo segue se la rinomini dentro tmux; un doppio clic la rinomina come sempre, e da lì il nome resta il tuo. Vedi [tmux](docs/manuale/092-terminale.md#tmux).
- **Chat dell'Assistente** (⌘J, o **Assistente** in basso a sinistra): chiedi qualsiasi cosa al Claude Code del Mac, che usa gli strumenti di Connector. Legge i server con l'accesso degli agenti acceso (database, Redis, log, stato, Docker, Git); per quelli con l'accesso spento chiede il permesso e li apre **solo per quella chat**. Risponde sulle funzioni di Connector cercando nella guida, apre viste, scrive query e comandi senza eseguirli e prepara le indagini. Modifiche e comandi che non sono letture aspettano sempre la tua approvazione. Si vedono gli strumenti usati, la schermata mandata e i server aperti; la conversazione resta solo finché Connector è aperto. Vedi [Chat](docs/manuale/104-assistente.md#chat).
- **Assistente con Claude Code del Mac**: i nuovi pulsanti ✨ usano il Claude Code installato sul Mac per dare una mano dove serve. Claude non ha strumenti e non esegue niente: riceve solo il testo necessario e risponde; quello che propone lo usi tu. Il contenuto dei file con segreti non viene mai mandato e i dati personali vengono mascherati. Impostazioni → **Assistente** per il modello (Sonnet di base) e lo spegnimento. Vedi [Assistente](docs/manuale/104-assistente.md).
- **Git: messaggio del commit con l'Assistente**: ✨ nella casella del messaggio lo scrive da solo, guardando il diff dei file del commit (spuntati e staged, oppure tutti) e imitando lingua e stile dei commit recenti; funziona anche sui repository dei server. **✨ Rivedi** controlla le modifiche prima del commit: bug probabili, password, `dd()`/`console.log` dimenticati, file da non committare. Vedi [Assistente → Git](docs/manuale/104-assistente.md#git).
- **Git: spiega un commit e risolvi i conflitti con l'Assistente**: **✨ Spiega** nella History riassume cosa cambia un commit e con quali rischi; sui file in conflitto **✨ Proponi una risoluzione** prepara la versione unita, che salvi tu dopo una conferma (il file non viene segnato come risolto finché non lo decidi). Vedi [Assistente → Git](docs/manuale/104-assistente.md#git).
- **Query con l'Assistente**: **✨ Chiedi** (⌘I) scrive la query a partire da cosa ti serve, usando lo schema del database (mai i dati); **✨ Correggi** accanto all'errore sostituisce la query sbagliata con quella corretta (⌘Z per tornare indietro); **✨ Perché è lenta?** sopra il piano di esecuzione spiega i passi costosi e propone gli indici. Le query vengono solo scritte, mai eseguite. Vedi [Assistente nelle query](docs/manuale/04-query.md#assistente-nelle-query).
- **Terminale con l'Assistente**: ⌘I apre una riga dove descrivi cosa vuoi fare e Claude scrive il comando nel terminale **senza Invio** (ripulito dai caratteri di controllo, così non parte mai da solo; bordo rosso in produzione). Dal tasto destro **✨ Spiega la selezione** e **✨ Spiega le ultime righe**. Vedi [Assistente nel terminale](docs/manuale/092-terminale.md#assistente-nel-terminale).
- **Log con l'Assistente**: **✨ Analizza** nei log in diretta (journal, Laravel, Docker), in Esplora i log e sui job falliti raggruppa gli errori, indica la causa probabile e i comandi per verificare. Vedi [Assistente → Log](docs/manuale/104-assistente.md#log).
- **Chiedi a Claude dalla palette**: ⌘K → **Chiedi a Claude…** (o scrivi la domanda e scegli l'ultima voce) apre il pannello dell'Assistente con il contesto della schermata usata per ultima: query e schema, terminale, stato git o log. Il contesto si vede e si può togliere. Vedi [Chiedi a Claude](docs/manuale/104-assistente.md#chiedi-a-claude).
- **Git: Changes per cartelle**: un pulsante sopra i file passa dall'elenco di tutte le modifiche alla vista per cartelle (albero con le cartelle compattate come `src/features/git`, numero di file, apri e chiudi tutte) e viceversa. Su ogni cartella: Stage o Unstage di tutta la cartella, Discard dei suoi file e una casella che spunta tutti i file per il commit. La scelta resta per tutti i repository. Vedi [Changes](docs/manuale/099-git.md#changes).
- **Terminale: schede da tastiera**: ⌘← / ⌘→ passano alla scheda precedente o successiva, ⌘1…⌘8 alla scheda con quel numero e ⌘9 all'ultima, mentre scrivi in un terminale (nell'editor e nella ricerca ⌘← / ⌘→ restano inizio e fine riga). Vedi [Più terminali](docs/manuale/092-terminale.md#piu-terminali-due-alla-volta).
- **Terminale: duplica, riordina, riapri**: tasto destro su una scheda → **Duplica** apre un nuovo terminale nella stessa cartella; le schede si riordinano trascinandole; ⌘⇧T (o **Riapri l'ultimo chiuso**) riapre l'ultimo terminale chiuso con il suo nome e la sua cartella, e in tmux si riaggancia alla sessione. Vedi [Più terminali](docs/manuale/092-terminale.md#piu-terminali-due-alla-volta).
- **Terminale: ⌘clic sui percorsi**: tenendo premuto ⌘ i percorsi di file nell'output (anche con la riga, come negli stack trace PHP e Laravel `x.php:123`, `x.php(45)`, `on line 12`) si sottolineano e un clic li apre nell'editor alla riga giusta; le cartelle si aprono nei File. Funziona anche dentro tmux e Claude Code. Vedi [Comodità](docs/manuale/092-terminale.md#comodita).
- **Terminale: pannello File**: il pulsante **File** apre accanto ai terminali i file della cartella della shell, che segue i `cd`. Un clic apre il file nell'editor, ⌥ clic su una cartella fa `cd`, trascinando un elemento sul terminale se ne scrive il percorso; dal tasto destro `tail -f`, `less`, scarica sul Mac, copia il percorso. Larghezza regolabile e ricordata. Vedi [File e terminale](docs/manuale/092-terminale.md#file-e-terminale).
- **tmux: finestre e comandi senza tasti**: sotto le schede, per il terminale in tmux, una striscia con le finestre della sessione (clic per passarci, **+** per una nuova, rinomina e chiudi dal tasto destro). Dal tasto destro sul terminale → **tmux**: dividi accanto o sotto, zoom del pannello, nuova finestra, stacca gli altri client, termina la sessione. Vedi [tmux](docs/manuale/092-terminale.md#tmux).
- **tmux: impostazioni automatiche**: nelle sessioni di Connector la rotellina scorre la cronologia (`mouse on`, per selezionare si tiene premuto Option) e notifiche e `cedit` funzionano su tutte le finestre (`allow-passthrough`), senza modificare `~/.tmux.conf`. Solo opzioni della sessione: le altre sessioni sul server non cambiano. La rotellina si disattiva in Impostazioni → Terminale → «Rotellina in tmux».
- **Terminale: in corso e finito sulle schede**: il pallino verde della scheda pulsa mentre nel terminale c'è qualcosa in corso; quando finisce e non stai guardando la scheda diventa azzurro fisso e la scheda si evidenzia, fino a quando la apri. Funziona per qualsiasi programma, anche dentro tmux e Claude Code. Se il lavoro è durato almeno 30 secondi e Connector è in secondo piano arriva anche una notifica del Mac («Ha finito dopo 2 min 15 s»), disattivabile con «Notifiche dal terminale». Anche il campanello e le notifiche dei programmi ora usano l'azzurro invece del pallino arancione. Vedi [Più terminali](docs/manuale/092-terminale.md#piu-terminali-due-alla-volta).

### Corretto

- **Questo Mac: i terminali restano aperti** quando passi a un server, a una risorsa o a un altro strumento. Prima, aprendo Questo Mac dalla barra laterale, i terminali si chiudevano appena andavi altrove.
- **Terminale: rinomina con doppio clic**: il campo del nome riceve subito il focus, con il cursore alla fine del nome (prima il terminale si riprendeva il focus). In tutte le finestre con un campo di testo il cursore parte dalla fine del valore.
- **Terminale: ⌘W** non chiude più il terminale quando il focus è nella casella di ricerca o nell'editor in basso.

## [1.14.0] - 2026-11-13

### Aggiunto

- **Client NetBird di questo Mac**: Connector legge lo stato del client NetBird del Mac (`netbird status`), senza token. Se è spento, chiede il login o non raggiunge il management, compare una striscia rossa in cima alla dashboard e l'avviso «Rete o NetBird non raggiungibili?» dice il motivo. In **Impostazioni → NetBird** c'è la riga **Client di questo Mac** (stato, IP, peer collegati, versione). Nella Panoramica del server, **Da questo Mac** dice se il collegamento è diretto (P2P) o passa da un relay, con la latenza. Vedi [NetBird](docs/manuale/11-multi-cliente.md#netbird).
- **Errori di connessione spiegati da NetBird**: quando un server non risponde in SSH (connessioni, File, Terminale, Git, agenti), il messaggio aggiunge cosa sa NetBird, per esempio «NetBird: il server è offline (peer «acme-prod», visto alle 14:32)» o «NetBird: il client NetBird di questo Mac richiede il login». Vale in ogni schermata, non solo nel monitoraggio.
- **Azioni sulle righe dal tasto destro**: nella vista tabella il tasto destro su una cella, oltre ai filtri, offre per le righe selezionate (o per quella cliccata) **Copia come** (TSV, CSV, JSON, tabella Markdown, SQL INSERT, SQL UPDATE, condizione WHERE sulla chiave), **Duplica**, **Imposta colonna a NULL** o al valore della cella, **Elimina**/**Ripristina** e **Apri in una query** con SELECT, UPDATE o DELETE sulle righe scelte. Le modifiche restano in sospeso fino ad **Applica**. Nei risultati delle query il tasto destro copia valore e righe. Anche il pulsante **Copia** ha i nuovi formati. Vedi [Menu del tasto destro](docs/manuale/03-dati.md#menu-del-tasto-destro).
- **Login NetBird scaduto**: se il login del peer di un server è scaduto, la scheda della dashboard, la notifica, l'errore e la Panoramica dicono **«login NetBird scaduto»** invece di «offline», con il suggerimento di rifare il login sul server o togliere la scadenza del peer nella console NetBird.

### Modificato

- **Strumenti della barra laterale in cartelle**: sotto Home, Questo Mac e Dashboard gli altri strumenti sono raccolti nelle cartelle **Più server**, **Confronti e copie** e **Produzione**, che si aprono e chiudono con un clic e ricordano la scelta. A cartella chiusa lo strumento aperto resta visibile. Vedi [La finestra](docs/manuale/01-introduzione.md#la-finestra).

- **Stato negli ultimi 30 giorni più compatto**: nella Panoramica del server la heatmap è più piccola e accanto, nello spazio prima vuoto, ci sono la percentuale di ore senza problemi, la legenda dei colori e lo stato di NetBird. Vedi [Stato negli ultimi 30 giorni](docs/manuale/11-multi-cliente.md#stato-negli-ultimi-30-giorni).

### Corretto

- Nella heatmap **Stato negli ultimi 30 giorni** le date sotto le colonne hanno anche il mese («13/11» invece di «13»).
- Nella scheda del server, la casella **Inoltra l'agente SSH di questo Mac** e il **?** sono allineati al testo.

## [1.13.0] - 2026-11-13

### Aggiunto

- **Indietro**: la freccia **←** in alto a sinistra nella barra laterale (anche compatta), o il tasto «indietro» del mouse, riporta alla schermata precedente e poi a quelle prima: strumenti, server, risorse, File, Terminale, Host, API, con schede e cartelle come le avevi lasciate. Le schede di modifica non vengono ricordate e le schermate di server o risorse eliminati vengono saltate. Vedi [Indietro](docs/manuale/01-introduzione.md#indietro).
- **Indagine con Claude Code del Mac**: in Nuova indagine, oltre agli agenti del server, si può scegliere **Claude Code del Mac**. Parte nel terminale di Questo Mac, senza shell né file del Mac, con sudo senza password spento. Legge segnalazione e screenshot da Connector con lo strumento `investigation_brief`, senza file scritti sul server o sul Mac. Raggiunge il server con gli strumenti di Connector e con `shell_exec`: i comandi che non sono semplici letture li approvi tu. Basta l'accesso degli agenti del server; la scelta viene ricordata. Vedi [Indagine con Claude Code del Mac](docs/manuale/103-agenti.md#indagine-con-claude-code-del-mac).
- **Accesso da Claude Code**: in Impostazioni si può attivare Connector come server MCP del Claude Code che usi nei tuoi progetti. Legge in sola lettura i server con l'accesso degli agenti attivo (database, Redis, log, stato, commit), come l'Agente su tutti i server, senza shell né modifiche. **Aggiungi a Claude Code** lo registra con `claude mcp add` per tutti i progetti. Funziona solo da questo Mac e mentre Connector è aperto, con un token che **Rigenera** revoca; le richieste dai browser sono rifiutate e le chiamate in produzione vanno nel registro. Vedi [Accesso da Claude Code](docs/manuale/103-agenti.md#accesso-da-claude-code).

- **Inoltro dell'agente SSH**: nella scheda del server, sotto l'autenticazione, **Inoltra l'agente SSH di questo Mac** permette a git sul server di fare push e pull con la tua chiave, senza chiavi senza passphrase sul server. Vale solo per il Terminale e il pannello Git, è spento di serie e non viene condiviso con il team; da attivare solo sui server di cui ti fidi. Il pannello Git lo suggerisce quando il remote rifiuta l'accesso. Vedi [Inoltro dell'agente SSH](docs/manuale/02-connessioni.md#inoltro-dell-agente-ssh).

### Modificato

- **Claude Code del Mac sempre disponibile**: con l'accesso degli agenti attivo, il menu **Agente** del Terminale e Nuova indagine propongono, sotto **Su questo Mac**, anche il Claude Code installato sul tuo Mac, come uno degli agenti del server. Non serve più la Modalità brave: i comandi sul server che non sono letture li approvi tu, come prima. La **Modalità brave** ora serve solo ad accendere sudo senza password a tempo, dal pulsante Brave. Vedi [Claude Code sul Mac](docs/manuale/103-agenti.md#claude-code-sul-mac).
- **Git, commit dei file scelti**: nella scheda Changes ogni file ha una casella (⇧-clic per un intervallo, la casella del gruppo per tutti). **Commit (N file)** include i file staged e quelli spuntati, senza doverli mettere in stage prima; il pulsante spento dice cosa manca. Il messaggio è semplicemente «Messaggio del commit». Messaggio, Amend e spunte restano passando a History o Branches. Vedi [Changes](docs/manuale/099-git.md#changes).
- **Git, diff**: in un file di Changes ogni blocco ha **↶ Annulla modifica** (in Side by side **⇥**) che riporta solo quel blocco com'era e salva subito il file, con la versione di prima nella cronologia locale; **Annulla tutte** nella barra del diff; frecce **↑ ↓** per passare tra le modifiche, con il loro numero; **Riga N** apre il file nell'editor alla riga del cursore; **Blame della riga** mostra commit, autore, data e messaggio della riga del cursore. **Commit** si attiva appena scrivi il messaggio: senza file spuntati né in stage diventa **Commit di tutti**, con conferma. Vedi [Changes](docs/manuale/099-git.md#changes).
- **Git, History**: grafo dei branch con linee e pallini colorati (anello per i merge, HEAD in evidenza) e nomi dei branch del colore della loro linea; i commit non ancora inviati segnati con ↑; filtri **Branch** e **Autori** con più scelte; **Cerca** per messaggio, autore, hash o branch; **Carica altri 200 commit** fino a 2000; **History del file** dal tasto destro in Changes; nei dettagli del commit il messaggio completo, l'email dell'autore e i parent cliccabili. Vedi [History](docs/manuale/099-git.md#history).
- **Git, cherry-pick e revert**: dal menu di un commit nella History, **Cherry-pick su …** copia le sue modifiche in un nuovo commit sul branch attuale e **Revert** crea un commit che le annulla, senza riscrivere la history (per i merge rispetto al primo parent). Con conflitti la barra gialla offre Continua e Abort. Vedi [History](docs/manuale/099-git.md#history).
- **Git, Pull con rebase**: Pull, **Pull con rebase** e Fetch sono un pulsante unico con la freccia per scegliere, che ricorda l'ultima scelta; i pulsanti in alto hanno l'etichetta. Durante un rebase con conflitti la barra gialla offre **Continua rebase** e **Abort rebase**. Vedi [Fetch, pull e push](docs/manuale/099-git.md#fetch-pull-e-push).

## [1.12.0] - 2026-11-12

### Aggiunto

- **Git** in File e nel Terminale: quando la cartella (o la shell) è in un repository git, nella barra compare il branch con i commit da inviare e ricevere e i file modificati, e un clic apre il pannello Git (i termini di git restano in inglese). **Changes**: file staged, modificati, untracked e in conflitto con diff e blame; stage e unstage, discard, commit (anche amend). Il diff si personalizza: **Unified** o **Side by side**, solo le righe cambiate, a capo, ingrandito in una finestra grande. **Fetch**, **Pull** (solo senza merge) e **Push** (crea l'upstream se manca). **History**: gli ultimi 200 commit con file e diff; branch, tag o checkout da un commit. **Branches**: checkout, new branch, merge (con Abort merge se ci sono conflitti), delete, remote branches, tag e stash. Le azioni mostrano prima il comando git esatto (fuori produzione partono subito solo stage, commit e fetch), in rosso quelle che possono far perdere lavoro; sui server di produzione chiedono sempre conferma e finiscono nel registro di produzione. La lettura non riscrive l'indice del repository e gira a bassa priorità; i repository di un altro utente non vengono letti finché non lo consenti; se il remote chiede una password il comando viene scritto nel terminale. Vedi [Git](docs/manuale/099-git.md).
- **Sistema**: in Host un clic su **Uptime** mostra gli ultimi avvii e se sono finiti con uno spegnimento regolare o di colpo, se serve un riavvio (e per quali pacchetti), il kernel in uso e quello installato, gli aggiornamenti in attesa con quelli di sicurezza per primi (dalla cache di apt, senza scaricare), gli aggiornamenti automatici e l'orologio, con gli avvisi e i comandi da scrivere nel terminale. Vedi [Sistema](docs/manuale/098-sistema-e-servizi.md#sistema).
- **Diagnosi dei servizi**: in Host un clic su **Servizi in errore** mostra ogni unità in errore (anche timer) e ogni servizio che si riavvia di continuo, con il motivo in parole (codice di uscita, crash, memoria esaurita, troppi tentativi), le ultime righe del log, i processi uccisi per memoria esaurita negli ultimi 7 giorni, le azioni sui servizi (Avvia, Riavvia, Azzera errore) e Chiedi a Claude Code. Vedi [Diagnosi dei servizi](docs/manuale/098-sistema-e-servizi.md#diagnosi-dei-servizi).
- **Prima di avviare un'analisi** di Host (CPU e memoria, spazio su disco, Sistema, Diagnosi dei servizi), un riquadro sotto la card spiega cosa mostra e cosa esegue sul server (comandi, durata, priorità, sudo), con **Avvia**, **Annulla** e **Non chiedere più**. Lo stesso per i link della Dashboard; la richiesta si riattiva nelle Impostazioni. Vedi [Prima di avviare un'analisi](docs/manuale/098-sistema-e-servizi.md#prima-di-avviare-un-analisi).
- **CPU e memoria**: in Host un clic su **Carico**, **Memoria usata** o **Swap usato** apre un pannello che si aggiorna ogni 3 secondi. A sinistra la CPU divisa fra programmi, sistema, attesa disco e steal (la CPU tolta dal fornitore della VPS), la memoria divisa fra programmi, condivisa, kernel, cache e libera, e la pressione (PSI). A destra i processi raggruppati per servizio systemd, container Docker o sessione utente, ordinabili per CPU o memoria. Gli **avvisi** spiegano cosa non va: memoria quasi finita o senza swap, steal alto, carico oltre 2× i core, processi al massimo da molto tempo, zombie, PHP-FPM con troppi figli per la RAM, Redis senza `maxmemory`, MySQL oltre metà della RAM, molta memoria in tmpfs o nel kernel. Connector non ferma niente: **Scrivi nel terminale** prepara il comando, **Chiedi a Claude Code** apre una Nuova indagine con la situazione. Lo stesso nella nuova scheda **CPU e memoria** di Questo Mac, app per app con la pressione della memoria; nella Dashboard **carico N×** e **mem. libera N%** aprono il pannello. Vedi [CPU e memoria](docs/manuale/097-cpu-memoria.md).

### Modificato

- **Guida**: al posto di un pulsante per ogni versione, **Novità della …** apre il tutorial dell'ultima e **Precedenti** elenca gli altri, così resta una riga sola. Vedi [Tutorial delle novità](docs/manuale/01-introduzione.md#tutorial-delle-novita).
- **File**: nella barra in alto pulsanti con icona, pulsanti con testo (Carica, Scarica), il campo Filtra e il badge del branch hanno la stessa altezza.
- **Messaggi uniformi**: conferme, avvisi ed errori delle azioni («Salvato …» nei Testi e nell'editor dei file, «Copiato», risultati di Docker, dei servizi, delle Impostazioni, dell'API, del registro di produzione, del rapporto brave, gli errori sui file e nel terminale, gli avvisi del team e lo zoom) non compaiono più in barre e scritte diverse per ogni schermata ma tutti nel riquadro in basso a destra, insieme alle attività, con icona, testo e **X**. Quelli verdi e azzurri si chiudono da soli dopo 5 secondi, gli avvisi dopo 10, gli errori restano; lo stesso messaggio ripetuto sostituisce il precedente. Vedi [Messaggi](docs/manuale/08-backup-e-trasferimenti.md#messaggi).
- Pannello attività: le operazioni concluse senza avvisi e senza file da mostrare (per esempio i caricamenti di file sui server) si chiudono da sole dopo 5 secondi; col mouse sopra restano aperte. Vedi [Pannello attività](docs/manuale/08-backup-e-trasferimenti.md#pannello-attivita).

### Corretto

- Git: passando col mouse su un file del pannello la riga diventava un po' più alta (per le icone delle azioni); ora le righe di Changes, History e Branches hanno altezza fissa.
- Git: con un file aperto nell'editor o nell'anteprima in basso, l'elenco dei file e il commit del pannello Git uscivano dal pannello e finivano sopra l'anteprima.
- Terminale: l'ultima riga (per esempio la barra di stato di tmux) poteva restare tagliata a metà in fondo, soprattutto a schermo intero, perché il margine sopra il terminale non veniva tolto dallo spazio disponibile.

## [1.11.0] - 2026-11-11

### Aggiunto

- **Spazio su disco**: in Host un clic su **Disco più pieno** o su un disco apre un pannello con le cartelle più grandi. Ci si scende dentro un livello alla volta, con i file grandi; usa `du` sul solo filesystem del disco, a bassa priorità e per al massimo 2 minuti, e con sudo legge anche le cartelle protette. **Cosa si può liberare** stima lo spazio recuperabile noto con il comando per liberarlo: cache e immagini Docker, journal, cache apt, log vecchi, kernel vecchi, log Laravel. Connector non cancella niente: **Scrivi nel terminale** prepara il comando, che esegui tu con Invio. **Chiedi a Claude Code** apre una Nuova indagine già compilata con la situazione del disco. Lo stesso nella nuova scheda **Disco** di Questo Mac, con le cartelle `target/` di Cargo, `node_modules` e le cache; nella Dashboard **disco N%** apre l'analisi. Vedi [Spazio su disco](docs/manuale/096-spazio-disco.md).

## [1.10.0] - 2026-11-10

### Aggiunto

- **Docker** sui server che lo hanno: una scheda nella barra del server con i container raggruppati per progetto compose (anche gli stack di Portainer), stato e health, immagine, porte, CPU e memoria dal vivo, riavvii e spazio occupato; log in tempo reale, grafici degli ultimi minuti (CPU, memoria, rete, disco) e dettagli (`docker inspect`, con le variabili d'ambiente nascoste) nel pannello in basso; Riavvia, Ferma, Avvia, Pausa, Kill ed Elimina sul container o sull'intero progetto, Shell nel container dal Terminale. Sotto-schede **Immagini**, **Volumi** (con le dimensioni su richiesta) e **Reti** con i container che li usano ed eliminazione di quello che nessuno usa; **Pulizia** con i `docker … prune` (container fermi, immagini senza tag o non usate, volumi anonimi, reti, cache di build) e lo spazio liberato, mai `volume prune -a`. Le azioni chiedono conferma e in produzione vanno nel registro; eliminare volumi in produzione chiede il nome del server. La scheda compare da sola quando Connector trova Docker (Host, monitoraggio o un controllo alla prima apertura); in Host una riga riassume i container. Serve che l'utente SSH sia nel gruppo docker. Vedi [Docker](docs/manuale/095-docker.md).
- **Monitoraggio dei container**: il server va in Problemi per un container unhealthy, in riavvio continuo, fermato per memoria esaurita (OOM) o uscito con errore dopo i tentativi di `on-failure`; i container fermati apposta non contano. Il primo giro dopo l'aggiornamento non manda notifiche. Vedi [Monitoraggio](docs/manuale/095-docker.md#monitoraggio).
- Agenti: nuovi strumenti `docker_status` e `docker_logs`, in sola lettura e con i log mascherati. Vedi [Cosa può fare l'agente](docs/manuale/103-agenti.md#cosa-puo-fare-l-agente).
- **Touch ID**: con **Blocca Connector con Touch ID** (Impostazioni, attivo di solito) la finestra si apre con Touch ID all'avvio e dopo il blocco dello schermo del Mac, mentre monitoraggio e agenti continuano. Senza Touch ID utilizzabile (Mac chiuso alla scrivania) la finestra non si blocca e la password sudo salvata chiede la password del Mac al massimo ogni 15 minuti. Vedi [Touch ID](docs/manuale/12-sicurezza.md#touch-id).
- **Password sudo ricordata**: nel dialogo della password sudo, **Ricorda per questo server** la salva su questo Mac (nella cassaforte delle password); poi azioni sui servizi, editor delle unità e modalità brave chiedono solo Touch ID. Se cambia sul server viene richiesta; **Dimentica** nel modulo del server. Vedi [Azioni sui servizi](docs/manuale/09-server-e-code.md#azioni-sui-servizi).

### Modificato

- **Una sola richiesta del Portachiavi**: le password stanno in una cassaforte cifrata con una sola chiave nel Portachiavi, quindi dopo un aggiornamento macOS chiede l'accesso una volta, non una per risorsa. Quelle salvate prima ci passano da sole la prima volta che servono (un'ultima richiesta ciascuna). Vedi [Password e segreti](docs/manuale/12-sicurezza.md#password-e-segreti).
- **Avvio più leggero**: editor SQL, Redis, terminale, file, API, Docker e gli strumenti si caricano la prima volta che li apri, non all'avvio.

## [1.9.0] - 2026-11-10

### Aggiunto

- **Monitoraggio per server**: il server (disco, carico, memoria, servizi, certificati) si controlla una volta sola per giro anche se ha più risorse monitorate, con una sua scheda nella Dashboard. Un disco pieno dà una sola notifica, e se il server non risponde in SSH le sue risorse non mandano notifiche in più per lo stesso motivo. Vedi [Dashboard](docs/manuale/11-multi-cliente.md#dashboard).
- **Manutenzione** di un server per 1–8 ore o fino a domani mattina, con una nota: i controlli continuano ma senza notifiche né messaggi ntfy. Si attiva dalla Dashboard, dalla Panoramica, dal tasto destro sul server e da ⌘K; il server ha una chiave inglese nella barra laterale. Vedi [Manutenzione](docs/manuale/11-multi-cliente.md#manutenzione).
- **ntfy**: gli allarmi del monitoraggio e della modalità brave possono essere pubblicati sul vostro server ntfy (es. `ntfy.sh` o uno vostro), sui topic indicati in ogni server. Token nel portachiavi, scelta degli eventi, **Invia prova**; si accende su un solo Mac del team. Vedi [ntfy](docs/manuale/11-multi-cliente.md#ntfy).
- **NetBird**: con l'API di NetBird un server che non risponde viene segnalato come «offline su NetBird (visto alle …)», e se NetBird vede tutto connesso l'avviso di rete suggerisce di controllare il client di questo Mac. Nella Panoramica lo stato del peer. Vedi [NetBird](docs/manuale/11-multi-cliente.md#netbird).
- **Stato negli ultimi 30 giorni**: nella Panoramica del server una heatmap ora per ora (verde, giallo, rosso) con la percentuale di ore senza problemi; una striscia delle ultime 24 ore sulla scheda del server e accanto ai server nella Home. Vedi [Stato negli ultimi 30 giorni](docs/manuale/11-multi-cliente.md#stato-negli-ultimi-30-giorni).
- Host: **Dal vivo**, grafici di CPU, memoria, rete e disco con un punto ogni 2 secondi. Vedi [Dal vivo](docs/manuale/09-server-e-code.md#dal-vivo).
- **Log** del server: errori Laravel degli ultimi giorni raggruppati per eccezione e messaggio (quante volte, prima e ultima, dove), ricerca nei log Laravel, Caddy, nginx e journal anche nei file ruotati e compressi, statistiche dell'access log del web server (Caddy, o nginx se Caddy non c'è: siti, 5xx, percorsi più lenti e più richiesti). Mostra la cartella e i file letti; se `storage/logs` è vuota cerca i `laravel*.log` sotto `storage`. Vedi [Log](docs/manuale/09-server-e-code.md#log).
- **Timeline** del server: modifiche del registro, agenti, modalità brave, cambi di stato del monitoraggio, indagini, manutenzione e commit dell'app in un'unica cronologia, con filtri per tipo. Vedi [Timeline](docs/manuale/09-server-e-code.md#timeline).
- **Risorse in sola lettura**: una risorsa segnata «Sola lettura» rifiuta ogni modifica (query che scrivono, griglia, struttura, import, ripristini, copie verso di lei, comandi Redis che scrivono, pubblicazioni MQTT), anche alle modifiche proposte dagli agenti. Pensato per le repliche. Lucchetto nella barra laterale. Vedi [Risorse in sola lettura](docs/manuale/12-sicurezza.md#risorse-in-sola-lettura).
- **Annulla in produzione**: prima di un UPDATE o DELETE su una connessione di produzione (dalla griglia, dall'editor SQL su una tabella sola o approvato a un agente) Connector salva le righe toccate; dal Registro produzione **Annulla questa modifica…** le riporta come prima, con l'anteprima delle istruzioni e una transazione. Le copie restano 30 giorni. Vedi [Annullare una modifica](docs/manuale/12-sicurezza.md#annullare-una-modifica).
- **Runbook**: procedure salvate come passi (comandi con il risultato atteso, oppure pause di conferma), eseguite su uno o più server un passo alla volta, con l'esito di ogni passo, il rapporto in Markdown e, se vuoi, l'esito su ntfy. Vedi [Runbook](docs/manuale/092-terminale.md#runbook).
- **Agente su tutti i server**: Claude Code sul Mac legge in sola lettura tutti i server con l'accesso degli agenti, con gli strumenti di lettura di Connector e il nome del server in ogni chiamata, per le domande che riguardano tutti i clienti. Nessuna shell né modifica; le chiamate in produzione vanno nel registro. Dalla Home e da ⌘K. Vedi [Agente su tutti i server](docs/manuale/103-agenti.md#agente-su-tutti-i-server).
- Dashboard: **Indaga** sulle schede in attenzione o con problemi apre una Nuova indagine con l'allarme già scritto. Vedi [Nuova indagine](docs/manuale/103-agenti.md#nuova-indagine).
- Agenti: **utente dedicato** sul server. Con «Avvia gli agenti come l'utente» (es. `agente`) Connector scrive i file della sessione nella sua home, cerca lì gli agenti e li avvia con `sudo -u`: l'agente legge solo quello che quell'utente può leggere. Vedi [Utente dedicato](docs/manuale/103-agenti.md#utente-dedicato).
- **Azioni sui servizi** in Host: con il tasto destro su un servizio, o dai pulsanti nel pannello del suo log, Riavvia, Ferma o Avvia, Ricarica, Reimposta errori, Abilita o Disabilita all'avvio. Le azioni usano sudo: con una regola NOPASSWD o la brave attiva partono subito, altrimenti Connector chiede la password sudo e la tiene solo in memoria, per quel server, per 15 minuti. Chiedono conferma e in produzione finiscono nel registro. Vedi [Azioni sui servizi](docs/manuale/09-server-e-code.md#azioni-sui-servizi).
- **Modifica del file di un servizio**: l'editor del file `.service`, con un override (`…service.d/override.conf`) proposto per i servizi installati dai pacchetti e l'originale accanto, le differenze, una copia `.bak` della versione precedente, poi `daemon-reload` e, se vuoi, il riavvio. **Ricarica systemd** nella tabella dei servizi diventa arancione quando un file è cambiato senza daemon-reload. Vedi [Modificare il file di un servizio](docs/manuale/09-server-e-code.md#modificare-il-file-di-un-servizio).
- Agenti: nuovi strumenti `host_status`, `laravel_errors`, `logs_search`, `logs_tail`, `web_stats`, `git_log`, `health_history`, `db_explain` e `investigation_note` (l'agente scrive le sue scoperte nella storia dell'indagine). Log e commit arrivano con password e dati personali mascherati. Vedi [Cosa può fare l'agente](docs/manuale/103-agenti.md#cosa-puo-fare-l-agente).

### Modificato

- Form del server riorganizzato: **Generale** (nome, workspace, tag, colore, note), **Sicurezza e condivisione** (produzione, team), **Dove si trova** (solo SSH), **App e monitoraggio** (percorso app, cartella di File, topic ntfy, peer NetBird), **Agenti** (accesso, utente dedicato, modalità brave).
- Impostazioni su due colonne quando la finestra è larga.
- Host → Laravel: icone sui pulsanti e lo stato dell'app accanto al titolo (in manutenzione, Horizon attivo, in pausa o fermo). Di **Pausa/Riprendi Horizon** e **Manutenzione/Fine manutenzione** compare solo quello che serve; quelli che tornano alla normalità sono verdi.
- Host: certificati HTTPS anche dei siti configurati in Caddy, e Caddy tra i servizi mostrati.

### Corretto

- Log → Errori Laravel: con log grandi la rotella poteva girare a lungo senza risultato. Ora sui file grandi si leggono solo gli ultimi 300 MB, le righe vengono tagliate e il filtro è più veloce. Compaiono i secondi passati, e dopo 50 secondi la lettura si ferma con un messaggio. Se i file non sono leggibili, il messaggio indica l'utente e i permessi.
- Agenti, **modifiche proposte su Oracle**: le istruzioni approvate ora girano davvero in una sola transazione. Prima ognuna veniva confermata subito, e se una delle successive falliva quelle precedenti restavano applicate. Ora un errore annulla tutto, come su MySQL, PostgreSQL, SQLite e SQL Server. Vedi [Modifiche proposte](docs/manuale/103-agenti.md#modifiche-proposte).

## [1.8.0] - 2026-11-09

### Aggiunto

- **Agenti: modalità brave**, per le emergenze. Claude Code installato sul Mac lavora sul server attraverso Connector, senza shell né file del Mac, con lo strumento `shell_exec`.
  - Le letture semplici partono subito. Gli altri comandi aspettano l'approvazione in una finestra dove si possono modificare, oppure si approvano automaticamente per qualche minuto.
  - I comandi pericolosi (dischi, riavvii, firewall, SSH, utenti, sudoers, file con segreti) chiedono sempre conferma.
  - **sudo senza password a tempo** per l'utente SSH: si attiva con la password sudo, che non viene salvata, con motivo e durata da 15 minuti a 4 ore. La regola va in `/etc/sudoers.d`, controllata con `visudo`. La toglie un timer sul server alla scadenza, oppure Revoca ora, Interrompi accesso o la chiusura della scheda di Claude Code, o la chiusura di Connector. Una regola accesa da un altro Mac, o rimasta dopo un riavvio, viene riconosciuta: blocca gli agenti sul server ed è revocabile.
  - Mentre è attivo, una barra rossa mostra il tempo che resta e gli agenti avviati sul server vengono chiusi. La barra si trascina dove serve e si riduce a una pastiglia con il tempo che manca.
  - Ogni risultato di `shell_exec` dice all'agente se sudo senza password è attivo in quel momento. L'agente sa anche che i comandi scritti con `!` in Claude Code girano sul Mac, non sul server.
  - Attivazione, comandi e revoca vanno nel registro anche sui server non di produzione.
  - Si accende server per server e non viene condivisa con il team.
  - **Prolunga** di 15 o 30 minuti dalla finestra o dalla barra rossa, senza ridigitare la password, entro un massimo in tutto. Ogni attivazione o prolunga ha un codice suo: i timer vecchi sul server non tolgono una regola prolungata.
  - **Solo servizi**: in alternativa a «tutto», sudo limitato a `systemctl`, `journalctl`, `service`, `nginx`, `supervisorctl`, `php-fpm` (elenco modificabile). La revoca funziona anche così.
  - **Touch ID** (o la password del Mac) per i comandi pericolosi, per attivare e per prolungare, chiesto da Connector anche se il comando è stato modificato nella finestra.
  - **Impostazioni → Modalità brave**: Touch ID, durata proposta e massima, approvazione automatica massima, comandi sempre pericolosi, letture in più, comandi di «solo servizi».
  - Finestra di approvazione più chiara: comando colorato (sudo, pipe e redirezioni, opzioni, stringhe), etichetta Lettura / Modifica / Pericoloso, comando originale barrato se lo modifichi.
  - **Rapporto d'intervento** per il cliente: dal registro, l'ultimo intervento sul server con riassunto (scritto da Claude Code con `intervention_summary`, modificabile), tabella dei comandi con esito e approvazione, cronologia; si copia o si salva in Markdown. Connector lo propone dopo una revoca.
  - **Visibile al team**: per i server condivisi un avviso cifrato nell'archivio del team; i colleghi vedono la fiamma sul server e chi l'ha acceso, fino a quando e perché.
  - **Barra dei menu**: 🔥 sull'icona, i server con sudo attivo e «Revoca sudo senza password».
  - Grafica: cornice rossa che pulsa sui terminali coinvolti, fiamma nelle linguette e nella barra laterale, anello del tempo che resta nella barra ridotta (ambra e poi giallo verso la scadenza), fiamma che si accende all'attivazione e voce che si spegne alla revoca.

  Vedi [Modalità brave](docs/manuale/103-agenti.md#modalita-brave).

## [1.7.0] - 2026-11-09

### Aggiunto

- **API**: un nuovo strumento del server, accanto a File, Terminale e Host, per chiamare servizi HTTP come con Insomnia o Postman.
  - Richieste salvate per server, in cartelle annidate che si riordinano trascinando. Tutti i metodi, con parametri, header, body (JSON, testo, form, multipart con file, file binario) e autenticazione (Bearer, Basic, API key, oppure ereditata dalla cartella).
  - Le richieste partono **tramite il server** (tunnel SSH, quindi `localhost` è il server) oppure **dirette** da questo computer. API c'è anche per i server senza SSH.
  - **Ambienti** con variabili `{{nome}}`; le variabili **segrete** stanno nel portachiavi. Ci sono anche valori dinamici come `{{$uuid}}` e `{{$timestamp}}`.
  - Risposta con il JSON formattato, gli header, i tempi e l'anteprima di immagini e HTML. La **cronologia** tiene le ultime 20 risposte di ogni richiesta, che si possono ripristinare.
  - **Importa** da curl (anche incollato nell'indirizzo), da Insomnia, da Postman e da OpenAPI/Swagger, e dalle **rotte dell'app Laravel** (`route:list`, con `APP_URL` come `base_url`). **Copia come curl** lascia i segreti come `{{nome}}`.
  - Si apre dalla barra del server, dalla Panoramica, dal tasto destro sul server e da ⌘K.

  Vedi [API](docs/manuale/094-api.md).

- API: **condivisione con il team**. Su un server condiviso, cartelle, richieste e ambienti (compresi i valori segreti, cifrati) viaggiano con il server. Le modifiche partono da sole dopo qualche secondo. Se un collega ha cambiato la raccolta nel frattempo, le due versioni si uniscono tenendo le richieste cambiate da te. Cronologia e controlli di salute restano personali. Vedi [Condivisione con il team](docs/manuale/094-api.md#condivisione-con-il-team).
- API: **controllo di salute** nel monitoraggio. Una richiesta salvata può essere inviata a ogni giro, con stato atteso, tempo massimo e testo che la risposta deve contenere. Compare nella sezione **API** della Dashboard con il grafico dei tempi, manda le notifiche come le risorse e va nella barra dei menu. Vedi [Controllo di salute](docs/manuale/094-api.md#controllo-di-salute).
- API: **strumenti per gli agenti**. `api_requests` elenca le richieste salvate e `api_call` invia quelle GET, HEAD e OPTIONS; gli altri metodi passano da `propose_api` e partono solo se approvi. Connector mette variabili e credenziali, l'agente vede `{{token}}` e la risposta senza cookie e con i dati personali mascherati. Vedi [Agenti](docs/manuale/094-api.md#agenti).

- **Agenti (MCP)**: OpenCode e Codex sui server dei clienti possono leggere database, Redis, code Laravel, MQTT e InfluxDB del server **attraverso Connector**, in **sola lettura**. Il pulsante **Agente** nel Terminale avvia l'agente già configurato; Connector apre sul server una porta verso il Mac sulla connessione SSH (le password restano nel portachiavi), con un token per sessione. Le query che scrivono sono rifiutate e su MySQL e Postgres girano in una transazione di sola lettura. **Dati personali mascherati** (email, telefono, codice fiscale, IBAN, indirizzi; password e token sempre) con colonne in più a scelta per risorsa. Una striscia mostra le chiamate in tempo reale con **Interrompi accesso**; in produzione tutto va nel registro. L'accesso è spento finché non lo attivi nel server. Vedi [Agenti (MCP)](docs/manuale/103-agenti.md).
- Agenti: **modifiche proposte**. Quando serve cambiare dei dati l'agente propone SQL (INSERT, UPDATE, DELETE con WHERE) o comandi Redis e spiega perché; Connector apre una finestra con il motivo, l'SQL **modificabile** e le righe che tocca adesso (lette con SELECT: prima dell'approvazione non si scrive nulla). **Approva** esegue tutto in una transazione, **Rifiuta** manda il motivo all'agente; dopo 10 minuti senza risposta non si applica nulla. In produzione tutto va nel registro. Vedi [Modifiche proposte](docs/manuale/103-agenti.md#modifiche-proposte).
- Agenti: **modifiche ai file proposte**. L'agente non modifica più da solo i file dell'app (PHP, Vue, Blade, configurazione): li propone a Connector, che mostra il motivo e le **differenze riga per riga** di ogni file, **modificabili** prima di approvare. Dopo l'approvazione Connector salva una copia dei file sul server e li scrive **tutti o nessuno**, e non scrive nulla se nel frattempo un file è cambiato. Connector avvia OpenCode senza i suoi strumenti di modifica e con la **conferma per i comandi della shell** che non sono di sola lettura; Codex parte con la sandbox in sola lettura. Vedi [File dell'app](docs/manuale/103-agenti.md#file-dell-app).
- Agenti: **File cambiati** nella striscia viola mostra i file dell'app cambiati da quando l'agente è partito, con le differenze. Distingue quelli approvati in Connector da quelli cambiati in altro modo (con git, anche dalla shell) e permette di **annullarli** uno per uno. Vedi [File cambiati](docs/manuale/103-agenti.md#file-cambiati).
- Agenti: **file con password e token** (`.env`, `auth.json`, `.npmrc`, `bootstrap/cache/config.php`, `deploy.php` di Deployer…). Connector riconosce il tipo di progetto e vieta all'agente di leggerli e di stampare le variabili d'ambiente (`env`, `tinker`, `config:show`). Sono **regole dell'agente**, non una garanzia: la striscia lo ricorda. Vedi [Password e token nei file](docs/manuale/103-agenti.md#password-e-token-nei-file).

- Agenti: **Nuova indagine**. Incolli la mail del cliente, aggiungi gli screenshot (incollati, trascinati o scelti), scegli server e agente.
  - Connector **maschera** email, telefoni, codici fiscali e IBAN, con un'anteprima modificabile di cosa riceve l'agente.
  - Carica sul server un brief con la segnalazione, le risorse e le **istruzioni per indagare** su un'app SinLog (modificabili).
  - Avvia l'agente nel Terminale: quando si collega, gli scrive di leggere il brief.
  - Le indagini restano in Connector, nella Panoramica del server, con storia, esito e stato, e si possono rilanciare.
  - Si apre da Home, ⌘K, menu Agente e Panoramica del server.
  
  Vedi [Nuova indagine](docs/manuale/103-agenti.md#nuova-indagine).

- Agenti: **Claude Code**, oltre a OpenCode e Codex. Si avvia con una configurazione solo per quella sessione, senza toccare `~/.claude`:
  - senza i suoi strumenti di modifica dei file;
  - con gli strumenti di Connector già permessi;
  - con la lettura dei file con password e token negata, anche dalla shell.
  
  Vedi [Permessi dell'agente](docs/manuale/103-agenti.md#permessi-dell-agente).
- Agenti: nel menu **Agente**, accanto a ogni agente, la versione sul server confrontata con l'ultima pubblicata. **Aggiorna** compare se ce n'è una più recente, **Installa** se manca. La voce scrive in un nuovo terminale il comando ufficiale (`curl …`), che esegui tu. Vedi [Aggiornare o installare un agente](docs/manuale/103-agenti.md#aggiornare-o-installare-un-agente).
- Agenti: **escludere una risorsa** dagli agenti (per esempio il database di un fornitore) è a portata di clic. C'è un'icona nella Panoramica del server, che mostra anche il badge «esclusa dagli agenti», e una voce nel tasto destro della barra laterale. Vedi [Attivare l'accesso](docs/manuale/103-agenti.md#attivare-l-accesso).
- Terminale: **⌘W** chiude il terminale in cui stai scrivendo, con la stessa conferma della ×. Vedi [Comodità](docs/manuale/092-terminale.md#comodita).

- Barra laterale, tasto destro: **Disconnetti** su una risorsa connessa e **Disconnetti tutte le risorse** su un server. Vedi [Modificare e duplicare](docs/manuale/02-connessioni.md).

### Corretto

- InfluxDB in **HTTPS su un indirizzo IP** raggiunto tramite SSH (per esempio `https://10.0.0.5:8086`): la connessione non partiva e dava un errore di configurazione TLS. Ora si collega; il certificato in quel caso non si può verificare attraverso il tunnel, ma la connessione resta protetta dal canale SSH. Con un nome host il controllo del certificato è completo come prima.
- Barra dei menu e notifiche del monitoraggio: le risorse compaiono come «server / risorsa», come nella Dashboard. Prima due risorse con lo stesso nome su server diversi non si distinguevano.
- Panoramica del server: le icone di ogni risorsa (predefinita, agenti, monitoraggio, modifica) sono sempre visibili, non solo al passaggio del mouse.
- Barra laterale: il **pallino verde** accanto a un server non resta più acceso senza connessioni attive. Lo accendono le risorse connesse e i terminali aperti, non la sessione di File (che resta aperta per riaprirlo subito) né un terminale con la shell terminata o la connessione caduta. All'avvio si riaprono solo le risorse della sessione precedente, non File e Terminale dei server.

## [1.6.0] - 2026-11-08

### Aggiunto

- **InfluxDB 2.x** come risorsa del server, in **sola lettura**, anche attraverso il tunnel SSH (niente più porta 8086 e Chrome): scelta del **bucket** e della **measurement**, **costruttore** della query con campi, **filtri sui tag** a cascata (es. sezione → macchina), intervallo e aggregazione automatica, la query **Flux** generata e modificabile a mano, **grafico** con un riquadro per campo, legenda cliccabile, valori al passaggio del mouse e zoom trascinando, **tabella** con «Campi in colonne» e copia, aggiornamento automatico. Le query che scrivono (`to()`, pacchetti come `http` o `sql`) sono rifiutate. Organizzazione, URL e token si leggono anche dal `.env` (`INFLUX_*`). Vedi [InfluxDB](docs/manuale/102-influxdb.md).
- InfluxDB: **schermo intero** per grafico e tabella (pulsante in alto a destra dei risultati o <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>F</kbd>, <kbd>Esc</kbd> per tornare): i riquadri del grafico si dividono l'altezza della finestra. Vedi [Grafico e tabella](docs/manuale/102-influxdb.md#grafico-e-tabella).
- **Tutorial delle novità**: alla prima apertura di una nuova versione una breve presentazione a schede delle novità, da saltare o da spegnere con «Non mostrare più» (si riattiva in Impostazioni). Il tutorial di ogni versione si rivede in **Guida → Tutorial delle novità** e nel capitolo Novità. Vedi [Novità e versione](docs/manuale/01-introduzione.md#novita-e-versione).

### Cambiato

- Barra laterale e Home: niente più etichetta rossa **PROD** accanto ai server di produzione (quasi tutti lo sono) e pallino grigio per i server senza un colore scelto. Restano la striscia rossa e il badge PRODUZIONE, le conferme rinforzate, il registro produzione e la scritta PROD negli elenchi in cui si sceglie una destinazione.

## [1.5.0] - 2026-11-08

### Aggiunto

- **Broker MQTT** come risorsa del server (MQTT 3.1.1 e 5, TLS, anche attraverso il tunnel SSH): sottoscrizioni salvate o al volo con `+` e `#`, messaggi in diretta con filtro, pausa ed esportazione, **albero dei topic** con l'ultimo valore, dettaglio in JSON, testo, esadecimale o base64 con le proprietà MQTT 5, **pubblicazione** con QoS, retain e proprietà, **ripubblica** e «modifica e invia», **cronologia** degli ultimi 50 messaggi inviati e **modelli** con nome. In produzione ogni pubblicazione chiede conferma e va nel registro. Vedi [MQTT](docs/manuale/101-mqtt.md).

- **Laravel**: **Rileva dal .env** nella Panoramica del server propone database, Redis e broker MQTT dell'app con le loro credenziali, e **Compila dal .env** riempie il form di una risorsa ([vedi](docs/manuale/02-connessioni.md#dal-env-dell-app-laravel)). Nei database con la tabella `migrations` la vista **Migrazioni** mostra i batch eseguiti e i file non ancora eseguiti ([vedi](docs/manuale/09-server-e-code.md#migrazioni)). Nel terminale **Artisan** elenca i comandi dell'app con un form per argomenti e opzioni, più **Tinker** ([vedi](docs/manuale/092-terminale.md#artisan)). In Host la sezione **Laravel** mostra scheduler, Horizon e stato delle migrazioni e permette `queue:restart`, `optimize:clear`, pausa di Horizon e manutenzione ([vedi](docs/manuale/09-server-e-code.md#laravel)).

- Tasto destro su una risorsa nella barra laterale: **Imposta come predefinita**.
- **Home** all'avvio (e con ⌘⇧H): ricerca su server e risorse, le risorse monitorate con un problema, **riprendi** l'ultima risorsa, i server e le risorse aperti di recente, le risorse predefinite e le tabelle preferite. La sessione precedente si riapre comunque in background; in Impostazioni si può partire invece dalla Dashboard o dall'ultima risorsa. Vedi [Home](docs/manuale/01-introduzione.md#home).
- **Impostazioni** (⌘, o la rotellina in fondo alla barra laterale): tema, zoom, **densità**, **colore di accento** e carattere dell'interfaccia; per il terminale carattere, dimensione, **schemi di colori** (Solarized, Dracula, One Dark, Nord, GitHub), cursore, righe di cronologia, copia alla selezione, Option come Meta; carattere e dimensione degli editor e a capo automatico nell'editor SQL; cosa mostrare all'avvio. Vedi [Impostazioni](docs/manuale/14-impostazioni.md).
- **Terminale pronto per Claude Code**: ⇧Invio va a capo senza inviare, quello che un programma copia sul server (Claude Code, vim, tmux) arriva negli appunti del Mac, colori a 24 bit, simboli della larghezza giusta e disegno più veloce. **Notifiche**: quando un programma suona il campanello in un terminale che non stai guardando, pallino sulla scheda e notifica del Mac. Vedi [Claude Code](docs/manuale/092-terminale.md#claude-code-e-altri-programmi-moderni).
- **Testi** in Questo Mac: editor a schede come Sublime Text per i file del Mac e i testi al volo, con ⌘N, ⌘O, ⌘S, ⌘P apri veloce, **Dividi** per due testi insieme o due punti dello stesso file, linguaggio, Formatta e Strumenti; le schede e i testi non salvati restano alla riapertura; si aprono file trascinandoli o con «Apri con → Connector» dal Finder. Vedi [Testi](docs/manuale/093-questo-mac.md#testi).
- **Questo Mac** nella barra laterale: il **terminale del Mac** (la tua zsh con il PATH di Homebrew, tmux, Claude Code, `cedit`) e i **file del Mac** con l'editor (eliminare sposta nel Cestino), senza SSH. Vedi [Questo Mac](docs/manuale/093-questo-mac.md).
- Editor dei file: **Formatta** anche SQL e XML; menu **Strumenti** (ordina righe, togli duplicati e spazi, maiuscole/minuscole, JSON indentato o su una riga, Base64, URL); **scorciatoie di Sublime Text** (⇧⌘L un cursore per riga, ⇧⌘D duplica, ⌃⌘↑↓ sposta, ⌘J unisce, ⌃⌘G tutte le occorrenze…). Vedi [Strumenti di testo](docs/manuale/091-file.md#strumenti-di-testo).
- **Modificare un file dal terminale**: `cedit file` nella shell (o tasto destro → Apri in modifica, o **Apri file…**) apre il file nell'editor di Connector, in basso nel Terminale, al posto di nano. Vedi [Modificare un file dal terminale](docs/manuale/092-terminale.md#modificare-un-file-dal-terminale).
- **tmux nel terminale**: per ogni server i nuovi terminali possono aprirsi in una sessione tmux che sopravvive alla chiusura della scheda, di Connector e alle cadute di rete; riaprendo il terminale ci si riaggancia. Il menu **tmux** elenca le sessioni sul server per agganciarle o terminarle. Il terminale si **riconnette da solo** se la connessione cade. Vedi [tmux](docs/manuale/092-terminale.md#tmux).
- Terminale: **tasto destro** con copia, incolla, cerca, comandi rapidi, Artisan, Mostra nei File e **Carica file qui**; **trascinando file dal Finder** sul terminale vengono caricati nella cartella della shell e i nomi scritti al prompt; incollare più righe su un server di produzione chiede conferma; le schede del terminale si riaprono con i loro nomi.
- **Pannelli ridimensionabili**: si trascinano e restano della misura scelta la colonna Sottoscrizioni, l'altezza del messaggio selezionato e la barra di pubblicazione di MQTT, l'altezza dell'editor SQL, la cronologia delle query e i canali Pub/Sub di Redis. Doppio clic sul bordo per la misura iniziale. Vedi [Introduzione](docs/manuale/01-introduzione.md#barra-laterale-e-pannelli-ridimensionabili).
- MQTT: tasto destro su una sottoscrizione per **modificarla** (topic, QoS, colore), disattivarla, salvarla o rimuoverla.

### Cambiato

- **Server con risorse**: le connessioni ora appartengono a un **server** (il tunnel SSH del cliente, inserito una volta sola, oppure «Questo computer» per Docker), che contiene N **risorse**: database di ogni tipo, Redis e S3. Clic sul server nella barra laterale: **Panoramica** con le risorse da avviare una per volta; doppio clic: apre la **risorsa predefinita** (la stella). Vedi [Server e risorse](docs/manuale/02-connessioni.md).
- **Barra del server** in alto: Panoramica, le risorse avviate e gli strumenti del server **File**, **Terminale** e **Host**, che non stanno più dentro i database e funzionano senza aprirne uno. Nella barra degli strumenti dei database restano Cerca, Code, Utenti, Processi, Replica.
- **Workspace** al posto di «Cliente / gruppo»: raggruppa i server per prodotto o area di lavoro (SinLog, Portale…), mentre il nome del server dice cliente e ambiente («Acme prod», «Acme uat»). Negli elenchi che mescolano più server (dashboard, query multi-server, confronti, copie) le risorse compaiono come «server / risorsa». Le voci «Dashboard clienti» e «Query multi-cliente» diventano **Dashboard** e **Query multi-server**.
- **Produzione**, colore, workspace e condivisione con il team sono del server e valgono per tutte le sue risorse e per File e Terminale.
- **Team**: si condivide il server con tutte le sue risorse (archivio in formato 2, sottocartella `srv`); le connessioni condivise dalla 1.4 non vengono più lette e vanno ricondivise. Vedi [Server condivisi con il team](docs/manuale/021-team.md).
- Host mostra un pulsante **Log** per ogni database che ha un suo percorso app Laravel (più app sullo stesso server).
- Al primo avvio le connessioni esistenti vengono raggruppate in server automaticamente, con una copia di sicurezza del database locale. Vedi [Dalla versione 1.4](docs/manuale/02-connessioni.md#dalla-versione-14).
- **Dashboard**: un campo **Cerca** (nome, server, workspace, tag) al posto della casella «solo tag sinlog». Le risorse non monitorate hanno una scheda senza numeri né grafici, e **Ricontrolla** controlla solo quelle monitorate.
- «Sorveglia» diventa **Monitora** (e «Sorveglianza» **Monitoraggio**). Vedi [Monitoraggio e notifiche](docs/manuale/11-multi-cliente.md#monitoraggio-e-notifiche).

### Corretto

- **Terminale**: la larghezza della finestra arriva al server anche se cambia mentre la shell si sta aprendo, quindi le righe non vengono più tagliate a 80 colonne.
- Barra laterale: il pallino del colore azzurro si vede anche sul server selezionato.
- Terminale: Option+5 scrive di nuovo `~` (e Option+ò `@`, Option+à `#`, Option+è `[`) con la tastiera italiana; Option resta Alt solo con le lettere.
- I campi di testo non mettono più la **maiuscola automatica** né correggono le parole («sinlog» resta «sinlog»), e non sottolineano più in rosso: valeva la correzione automatica di macOS.
- MQTT: la casella di una sottoscrizione la **disattiva** lasciandola nell'elenco (prima un topic non salvato spariva); la × la rimuove.

## [1.4.0] - 2026-11-08

### Aggiunto

- **Sorveglianza dei clienti con notifiche**: le connessioni sorvegliate (all'inizio quelle di produzione con tag `sinlog`; si cambia con l'occhio sulla scheda della dashboard o con il tasto destro nella barra laterale) vengono ricontrollate in background ogni 5, 15 o 30 minuti. Una notifica di macOS avvisa quando un cliente peggiora o torna a posto, solo dopo due controlli uguali di fila. Se non risponde quasi nessuno arriva un solo avviso «Rete o NetBird non raggiungibili?», e dopo lo stop del Mac il primo controllo non manda notifiche. Si può silenziare un cliente per qualche ora. Vedi [Sorveglianza e notifiche](docs/manuale/11-multi-cliente.md#monitoraggio-e-notifiche).
- **Icona nella barra dei menu e numero sul Dock**: numero di clienti con problemi, elenco per aprirli, «Controlla ora». Chiudendo la finestra Connector resta nella barra dei menu e continua i controlli (disattivabile); ⌘Q esce.
- **Grafici nella dashboard**: disco, carico, memoria, memoria Redis e job in coda nelle ultime 24 ore, 7 o 30 giorni, con l'avviso «disco pieno fra circa N giorni».
- **Modifica e Duplica** nel menu del tasto destro sulle connessioni. Il duplicato riusa le password dell'originale ed è privato. Vedi [Test, salvataggio, eliminazione](docs/manuale/02-connessioni.md#test-salvataggio-eliminazione).
- **Barra laterale ridimensionabile**: trascina il bordo destro per leggere i nomi lunghi delle connessioni (doppio clic per tornare alla larghezza iniziale).
- **Grafico dei risultati** nell'editor SQL: selettore Tabella / Grafico, linee sulle date e barre sui testi, fino a 4 serie. Vedi [Grafico dei risultati](docs/manuale/04-query.md#grafico-dei-risultati).
- **Spiega** (EXPLAIN) per MySQL, PostgreSQL e SQLite: piano di esecuzione ad albero con righe stimate e costo; segnala scansioni complete, indici non usati, filesort e tabelle temporanee. Con ANALYZE (solo SELECT) righe e tempi reali. Vedi [Piano di esecuzione](docs/manuale/04-query.md#piano-di-esecuzione-spiega).
- **Scadenza dei certificati HTTPS** dei siti configurati in nginx/Apache: nella scheda Host, nella dashboard e nelle notifiche (attenzione sotto i 21 giorni, problema sotto i 7).
- **Ripresa della sessione**: alla riapertura Connector riconnette le connessioni aperte e ritrova schemi e schede, comprese le query con il loro testo. Vedi [Riprendere da dove avevi lasciato](docs/manuale/01-introduzione.md#riprendere-da-dove-avevi-lasciato).
- **Comandi su più server**: lo stesso comando via SSH su più server, con esito e output di ognuno, `{app}` e campi `{{nome}}` da compilare. Vedi [Comandi su più server](docs/manuale/092-terminale.md#comandi-su-piu-server).
- **Registro produzione**: elenco locale delle modifiche fatte sulle connessioni di produzione (query, file, Redis, copie, ripristini, comandi). Vedi [Registro produzione](docs/manuale/12-sicurezza.md#registro-produzione).
- **Note del cliente** in vista: pulsante «Note» nell'intestazione della connessione, con il Markdown.
- **Log in tempo reale: notifica gli errori** quando Connector è in secondo piano.
- **Barra di stato** in fondo alla connessione: latenza misurata ogni minuto, percorso (SSH o diretto), da quanto è connessa.
- **Gesture**: swipe con due dita (o ⌘[ ⌘], tasti laterali del mouse) per tornare alla scheda precedente e andare avanti; pinch per lo zoom dell'interfaccia, ricordato. Vedi [Gesture del trackpad e zoom](docs/manuale/01-introduzione.md#gesture-del-trackpad-e-zoom).
- **Animazioni** brevi per menu, finestre, palette e avvisi (spente con «Riduci movimento»); segnaposto durante il caricamento dell'elenco degli oggetti.
- **Notifiche delle operazioni lunghe**: dump, ripristini, esportazioni e copie oltre i 20 secondi e query oltre i 30 secondi avvisano quando finiscono, se Connector non è in primo piano.

### Corretto

- Dashboard: le connessioni Oracle risultavano non raggiungibili (il controllo usava `SELECT 1` senza `FROM dual`).

## [1.3.0] - 2026-11-07

### Aggiunto

- **File sul server (SFTP e S3)**, come in Cyberduck o Transmit: sfoglia, carica (anche trascinando dal Finder su una cartella), scarica (anche trascinando sul Finder), rinomina, elimina, cambia i permessi e modifica al volo i file di testo. Dalle connessioni con tunnel SSH c'è la nuova scheda **File** (o tasto destro → «Sfoglia file sul server»), che usa la stessa sessione SSH; per i server senza database ci sono i nuovi tipi di connessione **SFTP** e **S3** (AWS, MinIO, Wasabi, R2…, anche attraverso il tunnel SSH). Un file sostituito mantiene proprietario, gruppo e permessi; quando la cartella lo consente viene scritto con un nome temporaneo e rinominato alla fine, così un trasferimento interrotto non rovina l'originale. Chi riceve dal team una connessione SFTP o S3 deve aggiornare Connector. Vedi [File sul server](docs/manuale/091-file.md).
- **Editor dei file adatto al tipo**: colori per PHP, Blade, HTML, CSS/SCSS, JS/TS, JSON, YAML, XML/SVG, Markdown, Python, SQL, `.env`, nginx, Dockerfile, shell e log; **Formatta** con Prettier (PHP compreso, stile Laravel); controlli mentre scrivi per JSON, YAML ed `.env` (anche gli spazi senza virgolette che bloccano Laravel); **Verifica PHP** con `php -l` sul server, fatta anche prima di salvare. I log si aprono dalla fine con errori e avvisi colorati; anteprima di immagini e Markdown affiancato. Vedi [Modificare un file](docs/manuale/091-file.md#modificare-un-file).
- **Modifiche e confronti nell'editor dei file**, come in git: righe tolte e aggiunte evidenziate, **Annulla modifica** sul singolo blocco, vista unica o affiancata. Confronto anche con il `.env.example` (con le variabili mancanti), con un altro file o con lo stesso file su un'altra connessione. Prima di salvare Connector avvisa se il file è cambiato sul server nel frattempo e propone il confronto. **Cronologia locale** delle versioni sovrascritte, con confronto e ripristino. **Zoom** dell'elenco dei file e dell'editor (⌘+ / ⌘− / ⌘0) e anteprima a **schermo intero**. Vedi [Vedere e annullare le modifiche](docs/manuale/091-file.md#vedere-e-annullare-le-modifiche).
- **Spostare file e cartelle remoti**: trascinandoli su una cartella (anche del percorso in alto), con «Sposta in…» o con taglia e incolla (⌘X / ⌘V). **Nuovo file** dalla barra o dal tasto destro, che si apre subito nell'editor. Vedi [Spostare file e cartelle](docs/manuale/091-file.md#spostare-file-e-cartelle).
- **Terminale SSH** nelle connessioni con SSH e in quelle SFTP: più terminali a schede, due visibili insieme (affiancati o uno sopra l'altro), sulla stessa sessione SSH del tunnel. Comandi rapidi salvati (anche da ⌘K, con `{app}` per il percorso Laravel), «Apri terminale qui» dai File e «Mostra nei File» dal terminale, ricerca nell'output, zoom, riconnessione, registrazione della sessione su file. Su produzione bordo rosso e conferma. Vedi il capitolo [Terminale](docs/manuale/092-terminale.md).
- **Avviso di nuova versione**: Connector controlla nell'archivio del team se è uscita una versione più recente e la segnala in fondo alla barra laterale, con le novità di tutte le versioni successive alla tua. **Scarica e apri** scarica il `.dmg` (controllato), lo apre e propone di uscire per sostituire l'app. Anche da ⌘K, «Verifica aggiornamenti di Connector». Per chi è collegato al team; la prima versione segnalata sarà la successiva alla 1.3.0, che va installata a mano. Vedi [Aggiornare](docs/manuale/015-installazione.md#aggiornare).

### Corretto

- Team: se nella cartella indicata non c'è ancora un archivio, l'errore ora suggerisce «Crea archivio team» (va fatto una volta sola, dal primo del team).

## [1.2.0] - 2026-11-07

### Aggiunto

- **Connessioni SQL Server e Oracle**: albero degli oggetti, griglia con filtri e modifiche, editor SQL (batch separati da `GO` per SQL Server; `;` e blocchi PL/SQL chiusi da `/` per Oracle, con autocommit disattivabile e pulsanti Commit/Rollback), DDL, scheda «Info», esportazione, ricerca e processi, anche attraverso il tunnel SSH. Per Oracle non serve installare nulla. Dump, gestione utenti, modifica della struttura, importazione, copia e confronti restano per MySQL, PostgreSQL e SQLite. Chi riceve dal team una di queste connessioni condivise deve aggiornare Connector: le versioni precedenti la segnalano come errore di sincronizzazione e la saltano. Vedi [SQL Server](docs/manuale/02-connessioni.md#sql-server) e [Oracle](docs/manuale/02-connessioni.md#oracle).
- **Copia rapida fra connessioni**, come in Navicat:
  - **trascina** tabelle (anche più d'una) o righe selezionate su un'altra connessione nella barra laterale; tenendo il puntatore fermo, la connessione si apre e puoi rilasciare su una sua tabella;
  - in alternativa, con il **tasto destro**: «Copia in ▸ connessione» e «Importa da altra connessione…».

  Le righe già presenti vengono aggiornate, oppure lasciate com'erano, a scelta; le tabelle mancanti possono essere create. Vedi [Copia rapida](docs/manuale/08-backup-e-trasferimenti.md#copia-rapida).
- **Confronto dati**: confronta riga per riga la stessa tabella su due connessioni (per chiave primaria): righe identiche, diverse (con le colonne che cambiano), solo da una parte. Con un clic copia le righe mancanti o diverse da una parte all'altra, oppure elimina quelle in più. Dal tasto destro su una tabella («Confronta dati con») si apre come scheda della connessione; dalla barra laterale come pagina a sé. Vedi [Confronto dati](docs/manuale/11-multi-cliente.md#confronto-dati).
- **Vista affiancata**: due connessioni una accanto all'altra (pulsante «Affianca» nell'intestazione), o la stessa due volte per vedere due tabelle; la barra centrale si trascina per regolare la divisione. Tabelle e righe si trascinano da un pannello all'altro, anche sulla tabella aperta. Vedi [Vista affiancata](docs/manuale/01-introduzione.md#vista-affiancata).
- **Editor dei valori lunghi e JSON**: il pannello del valore in fondo alla tabella diventa un editor (JSON indentato, colorato e controllato, numeri conservati come sono scritti). «Applica» (⌘Invio) aggiunge il valore alle modifiche in sospeso; il JSON compatto viene salvato di nuovo compatto. Vedi [Modificare valori lunghi e JSON](docs/manuale/03-dati.md#modificare-valori-lunghi-e-json).
- **Profili di copia**: una copia rapida o completa (con mappatura e anonimizzazione) si salva con un nome e si rilancia con un clic dalla pagina «Profili di copia» o da ⌘K, con l'esito dell'ultima esecuzione. Vedi [Profili di copia](docs/manuale/08-backup-e-trasferimenti.md#profili-di-copia).
- **Scheda «Info» della tabella**: righe, peso (dati, indici, spazio libero), date di creazione e ultima modifica, auto-increment con la percentuale del massimo usata, indici con dimensione e utilizzi (quelli mai usati sono segnalati), attività dal riavvio del server, ultimi record e righe create al giorno negli ultimi 30 giorni, con suggerimenti. Vedi [Informazioni sulla tabella](docs/manuale/03-dati.md#informazioni-sulla-tabella).
- **Conteggio automatico delle righe** per le tabelle sotto i 50 MB, anche dopo un filtro; soglia modificabile dalla freccia accanto a «Conta».
- **Palette dei comandi** (⌘K): connessioni, tabelle delle connessioni aperte, query salvate e azioni, scrivendo poche lettere. Mostra per prime le tabelle **preferite** (tasto destro → «Aggiungi ai preferiti») e le recenti. Vedi [Palette dei comandi](docs/manuale/01-introduzione.md#palette-dei-comandi).

## [1.1.0] - 2026-11-06

### Aggiunto

- **Connessioni condivise con il team**: spunta «Condivisa con il team» e la connessione compare a tutti i colleghi, password comprese. L'archivio sta cifrato su un server SSH condiviso dal team e non servono account: bastano la propria chiave SSH e la passphrase del team. Vedi il capitolo [Connessioni condivise con il team](docs/manuale/021-team.md).
- **Tema chiaro, scuro o del sistema**, da scegliere in fondo alla barra laterale. Anche l'editor SQL e la barra del titolo seguono il tema.

## [1.0.1] - 2026-11-06

Prima versione distribuita come app per macOS.

### Aggiunto

- Pacchetto per macOS: un unico `.dmg` per Mac con processore Apple e Intel, da trascinare in Applicazioni. Istruzioni nella guida, capitolo [Installare Connector](docs/manuale/015-installazione.md).
- Nuova icona dell'app.

### Corretto

- Dump e ripristino delle connessioni **senza SSH** trovano `mysqldump`, `pg_dump`, `psql` e `docker` installati con Homebrew, Postgres.app, Docker Desktop od OrbStack anche quando Connector è aperto dal Finder.

## [1.0.0] - 2026-11-06

Prima versione: il client per i database e Redis dei server remoti, raggiunti con un tunnel SSH (anche attraverso NetBird).

### Connessioni e sicurezza

- Connessioni MySQL/MariaDB, PostgreSQL, SQLite e Redis, raggruppate per cliente, con tag, colore e ricerca.
- Tunnel SSH con ssh-agent, file chiave o password. Alla prima connessione viene chiesto di confermare la chiave del server; se una chiave nota cambia, la connessione viene bloccata.
- Password solo nel Portachiavi di macOS, mai in file.
- Connessioni di **produzione** con striscia rossa, badge PROD e conferme rinforzate su ogni azione distruttiva.
- Più connessioni aperte insieme, ognuna con il proprio stato (database, schede, query, chiave Redis). Doppio clic per connettersi.
- Nella cronologia delle query le password scritte a mano vengono oscurate.

### Database SQL

- Barra degli strumenti con database o schema selezionabile, elenco degli oggetti filtrabile e ridimensionabile, schede.
- Griglia dei dati con:
  - filtri su più campi, anche dal menu del tasto destro;
  - ordinamento, colonne nascoste, colonne ridimensionabili e ricordate per tabella;
  - modifica, inserimento ed eliminazione delle righe con anteprima SQL.
- Editor SQL con sessione dedicata per scheda, più istruzioni, interruzione della query, cronologia, query salvate (anche per tutte le connessioni) e autocompletamento.
- Editor della struttura: colonne e indici, con anteprima degli ALTER.
- **Cerca** un valore in tutte le tabelle, oppure un nome o un testo nella struttura: colonne, indici, chiavi esterne, viste, procedure, trigger.

### Utenti e permessi

- Gestione di utenti MySQL/MariaDB e ruoli PostgreSQL:
  - creazione, password con generatore, rinomina, blocco, eliminazione (con riassegnazione degli oggetti su PostgreSQL);
  - permessi per ambito, attributi e appartenenza ai ruoli.
- Le password non finiscono mai in cronologia. Su PostgreSQL vengono inviate come hash SCRAM-SHA-256.

### Backup e trasferimenti

- Dump in `.sql.gz`, `.sql`, oppure CSV o JSON con un file per tabella in `.zip`; ripristino da `.sql`/`.sql.gz`.
- Esportazione di tabelle e query in CSV, JSON o SQL INSERT; import di file CSV con mappatura delle colonne.
- Copia di dati tra connessioni con anonimizzazione deterministica (email, nomi, telefoni finti, hash…).
- Pannello delle attività in background, con avanzamento e annullamento.

### Redis

- Browser delle chiavi con SCAN, vista ad albero, TTL, rinomina ed eliminazione con UNLINK. DB selezionabile in qualsiasi momento.
- Valori JSON ad albero, valori PHP serializzati (Laravel) leggibili. Ricerca dentro un valore e in tutta una chiave (hash, list, set, zset, stream).
- Azioni su tutte le chiavi di un pattern (export, copia, TTL, eliminazione), analisi della memoria per prefisso, code Laravel, Pub/Sub, console, grafici, slowlog e MONITOR.

### Server e SinLog

- Stato del server via SSH in sola lettura: dischi, memoria, carico, servizi systemd e log in tempo reale, compresi i log Laravel.
- Code Laravel e job falliti, con retry ed eliminazione; stato della replica MySQL; processi attivi.

### Strumenti multi-cliente

- **Dashboard clienti**: controllo di tutti i clienti in un colpo (raggiungibilità, code, dischi, memoria, servizi, replica).
- **Query multi-cliente** di sola lettura, con risultati uniti.
- **Confronto schemi**, con uno script suggerito che non viene mai eseguito.

### Interfaccia e guida

- Barra laterale compattabile (<kbd>⌘</kbd> <kbd>B</kbd>), form della connessione su due colonne per gli schermi larghi.
- **Guida** in app (<kbd>F1</kbd>) con indice, ricerca, screenshot e «?» contestuali nelle schermate.
