# Servizi MCP

I tuoi server MCP (per esempio il gestionale dei task) stanno nella barra a sinistra, nella cartella **Servizi MCP**, come le [Pagine web](0935-pagine-web.md): uno per riga, con il tasto destro per affiancarlo, modificarlo nelle Impostazioni o spegnerlo. Si aggiungono, o si importano da Claude Code, in **Impostazioni → Assistente → Server MCP** (vedi [Server MCP](104-assistente.md#server-mcp)). La cartella si sposta trascinandone il titolo.

Cliccando un server si apre la sua **dashboard**: dei box che chiamano gli strumenti del server **direttamente, senza Claude**, e ne mostrano il risultato. È immediato e non consuma la quota di Claude: adatto alle cose che guardi ogni giorno, come i task assegnati a te o quelli in corso. Il pulsante del pannello, in alto a destra, apre a lato le linguette **Chat**, **Strumenti** e **Registro** (riapre l'ultima usata; lo stesso pulsante lo chiude). Se la pagina è stretta (in una linguetta laterale o in una finestra piccola) il pannello la occupa tutta e la dashboard torna con la **×** del pannello. La [chat](#chat) serve per le domande a parole e per farsi costruire i box.

I box funzionano con i server HTTP; quelli SSE o avviati con un comando si usano solo dalla chat.

Per mettere insieme i dati di più servizi, delle ore lavorate e delle API dei portali in un unico posto ci sono le [dashboard personali](11-multi-cliente.md#dashboard-personali), costruite dalla chat dell'Assistente.

## Strumenti

La linguetta **Strumenti** del pannello elenca gli strumenti del server (↻ li ricarica, **Cerca** li filtra). «modifica» accanto a uno strumento vuol dire che non si dichiara di sola lettura e può cambiare dati.

Scelto uno strumento, c'è un campo per ogni parametro (* obbligatorio): testo, numero, casella, scelta da un elenco, valori separati da virgola per le liste, JSON per i parametri complessi. ▶ (o <kbd>⌘↵</kbd>) lo esegue e il risultato compare sotto. Il pannello e la divisione tra modulo e risultato si trascinano.

## Box

**Aggiungi** mette lo strumento, con i valori del modulo, nella dashboard sotto un nome. Scrivi `{{nome}}` in un campo per farti chiedere il valore ogni volta (per esempio un box «Registra ore» con `{{task}}` e `{{ore}}`).

- Un box di uno strumento di sola lettura e senza valori da chiedere si aggiorna da solo quando apri la dashboard, con ↻ e, se vuoi, ogni 5, 15 o 60 minuti. Gli altri partono solo con ▶.
- **Aggiorna**, in alto, aggiorna tutti i box che si aggiornano da soli.
- Il risultato è una **tabella** quando è un elenco di oggetti (anche dentro un oggetto, come `{"tasks": [...]}`), con il filtro e la copia per un foglio di calcolo quando le righe sono tante; altrimenti è testo. Dal menu del box (⋯ o tasto destro sul titolo) scegli la vista: **Automatica**, **Tabella**, **Elenco** (il nome in evidenza e gli altri campi sotto) o **Testo**.
- Sempre dal menu: **Rinomina**, **Modifica i valori** (apre il modulo negli Strumenti; **Aggiorna il box** li salva), larghezza e altezza (piccola, media, grande), ogni quanto aggiornarlo, **Togli dalla dashboard** (sul server non cambia nulla).
- Per una misura su misura trascina l'**angolo in basso a destra** del box: segue la griglia della dashboard (da 1 a 6 colonne, e righe da 52 punti) e mostra la misura mentre trascini. Doppio clic sull'angolo, o una misura scelta dal menu, torna alle misure fisse.
- Si spostano trascinandoli per la maniglia a sinistra del titolo.

I box sono anche nella palette <kbd>⌘K</kbd>, come i server: scegliendone uno si apre la dashboard e il box si aggiorna.

## Tabelle

Le tabelle dei box, e del pannello Strumenti, hanno l'intestazione in evidenza e ferma in alto, le righe a zebra e i valori mostrati secondo il tipo di colonna:

- i **numeri** a destra, con la virgola dei decimali e i separatori delle migliaia;
- le **date** abbreviate («23/11 18:30», con l'anno solo se non è quello corrente; il valore completo passando sopra);
- vero / falso come ✓ e —;
- gli **stati** e le **priorità** (colonne che si chiamano status, stato, priority, priorità…) come etichette colorate: rosso per alta o urgente, arancio per media o in attesa, blu per in corso, grigio per aperto o da fare, verde per bassa o fatto; lo stesso colore hanno le etichette dei box a elenco;
- i **link** cliccabili.

Un clic sull'intestazione **ordina** la colonna (di nuovo per l'ordine inverso, una terza volta per toglierlo); le priorità si ordinano dalla più urgente. Le colonne si **allargano** trascinando il bordo dell'intestazione, con doppio clic per adattarle al contenuto. Un clic su una riga apre sotto il **dettaglio** con tutti i campi e il testo completo (la copia li prende come JSON; <kbd>Esc</kbd> lo chiude).

Nel menu del box: **Righe a zebra**, **Righe compatte**, **Colonne…** (quali mostrare), **Togli l'ordinamento**, **Larghezze automatiche**. Ordinamento, colonne e larghezze restano per ogni box. Anche la chat può cambiarli («nascondi la colonna id e ordina per scadenza»).

### Filtri

Sopra le righe ci sono i **filtri**: una casella **Cerca** (in tutte le colonne) e, per le colonne con pochi valori (un gruppo, uno stato, un progetto), un pulsante per ogni valore con quante righe lo hanno. Un clic tiene solo quelle righe; più valori della stessa colonna si sommano, colonne diverse si combinano. In fondo a destra «3 di 11 righe» e **×** per toglierli tutti. Con <kbd>⌥</kbd> e un clic su una cella di una di quelle colonne filtri subito su quel valore. I pulsanti scelti restano nel box; la ricerca no.

Dal menu del box: **Filtri** li mostra o li nasconde, **Colonne dei filtri…** sceglie quali colonne hanno i pulsanti (nessuna spuntata: le sceglie Skipper), **Togli i filtri**. Anche la chat li imposta: «nella tabella dei monitor metti i filtri per gruppo», «mostrami di partenza solo il gruppo Portale». I filtri cambiano solo quello che vedi: l'[avviso](11-multi-cliente.md#avvisi-delle-dashboard) di un box guarda sempre tutte le righe. Gli elenchi hanno gli stessi filtri sul gruppo e sull'etichetta.

### Colori a regole

La chat può colorare le celle di una colonna secondo il valore, con un pallino prima del numero: «uptime sotto 98 rosso, sotto 99,5 arancio, altrimenti verde», «giorni alla scadenza del certificato sotto 14 in rosso». Vale la prima regola che si applica; i numeri si leggono anche con l'unità («99,3%», «7 gg», «178 ms»). Il valore resta quello vero, quindi si ordina e si filtra come gli altri.

### Chiedi su questa riga

Tasto destro su una riga (di una tabella, di un elenco o di una griglia di stato), oppure ✨ **Chiedi** nel dettaglio della riga: scrivi la domanda («perché è sotto il 99%?», «cosa devo controllare?») e la chat la riceve con tutti i campi di quella riga.

## Chat

La linguetta **Chat** del pannello è la chat della pagina: il Claude Code del Mac con gli strumenti di **quel** server e di Skipper (anche le [Ore lavorate](0939-ore-lavorate.md)). Ogni server ha la sua chat, che resta finché Skipper è aperto; **Nuova** ne apre una nuova (con conferma e qualche secondo per annullare) e **Riassumi** riparte da un riassunto di questa, come nella [chat dell'Assistente](104-assistente.md#nuova-chat-e-riassunto). Le regole che le chiedi di ricordare («le descrizioni sempre in inglese») vanno nella [memoria](104-assistente.md#memoria) di quel servizio e valgono per le chat successive. Chiedi per esempio:

- «Quali task ho assegnati, in ordine di priorità?», «Registra 2 ore sul task del preventivo»: risponde nella chat;
- «Crea un box con i miei task in corso, come elenco», «Mettimi in dashboard le ore lavorate di oggi per progetto, come grafico a barre», «Togli il box delle scadenze», «Nel box dei task aggiungi la colonna scadenza»: cambia la dashboard.

Usa gli strumenti del server secondo i loro [permessi](#permessi): di partenza senza chiedere conferma, anche quelli che scrivono, come la [chat dell'Assistente](104-assistente.md#server-mcp).

## Box creati dalla chat

Un box costruito dalla chat (con ✨ accanto al titolo) è una **ricetta**: le chiamate da fare al server e una piccola trasformazione che ne ricava una di queste viste:

- **Tabella** (vedi [Tabelle](#tabelle)).
- **Elenco**: un pallino colorato per lo stato, le voci fatte in grigio e barrate, un valore a destra (una scadenza, delle ore), i gruppi con il loro titoletto e il conteggio («per progetto»), il link aperto con un clic sulla voce, i [filtri](#filtri) per gruppo e per etichetta.
- **Numeri chiave**: numeri grandi nel loro formato (ore come «7:30», percentuali, euro), con la variazione ▲/▼ in verde o rosso, la barra verso un obiettivo («6:30 su 8:00»), un piccolo andamento sotto e un colore d'allarme.
- **Barre** e **linee**: passando sopra, un riquadro con tutte le serie; barre orizzontali quando le etichette sono lunghe (nomi di progetti o task) e barre impilate; valori sulle barre quando c'è spazio; la legenda nasconde o mostra una serie con un clic; linee con i punti, l'area sfumata e una guida verticale.
- **Ciambella**: come si divide un totale (ore per progetto, task per stato), con il totale al centro e la legenda con valori e percentuali; le fette più piccole vanno in «Altro».
- **Avanzamento**: una barra per voce, valore su massimo con la percentuale (ore registrate su ore stimate), rossa oltre il 100%.
- **Linea del tempo**: la giornata a blocchi orari, una riga per progetto (per esempio dalle [ore lavorate](0939-ore-lavorate.md)), con orari e durata passando sopra.
- **Griglia di stato**: una tessera colorata per ogni monitor, server o servizio (verde su, rosso giù, arancio in allarme), con un valore breve («178 ms»), raggruppate con quante sono giù per gruppo. In alto **Solo problemi**, la ricerca e i filtri per gruppo; un clic apre il link o mostra i campi. Adatta a Uptime Kuma e simili: «i monitor come griglia di stato, per gruppo».
- **Testo** in Markdown.

Basta chiederla a parole: «le ore di oggi per progetto come ciambella», «quanto manca alle 8 ore», «la mia giornata come linea del tempo», «i task per scadenza, raggruppati per progetto». Dopo averla scritta Claude non serve più: Skipper rifà le chiamate e la trasformazione da solo, all'apertura della pagina, con ↻ o ogni tot minuti, senza consumare la quota. Le date si aggiornano da sole («oggi», «lunedì di questa settimana»).

La trasformazione è codice scritto da Claude: Skipper la esegue isolata, senza accesso alla rete né al resto dell'app, e la ferma se dura più di qualche secondo. Si aggiorna da solo un box che usa solo strumenti di sola lettura; gli altri partono con ▶.

Dal menu del box: **Chiedi una modifica alla chat**, **Mostra la ricetta**, **Duplica**, oltre a nome, dimensioni, aggiornamento e **Togli**. Se un box si rompe (per esempio il server ha cambiato il formato dei dati), mostra l'errore e **Sistemalo**: lo rimanda alla chat, che corregge la ricetta.

Ogni volta che la chat cambia un box, Skipper tiene la versione di prima (le ultime 10): dal menu del box **Annulla l'ultima modifica della chat** la rimette com'era, **Versioni precedenti…** fa scegliere quale. Anche il ripristino diventa una versione, quindi si può tornare indietro. Le modifiche di vista che fai tu (zebra, filtri, ordinamento) non contano come versioni.

Se un aggiornamento non riesce (il servizio non risponde, un errore di rete) il box **tiene gli ultimi dati** e mostra sopra una striscia arancio, «Aggiornamento non riuscito alle 20:10: … · dati delle 19:40», con **Riprova** e **Sistemalo**. Quando i dati sono più vecchi del doppio dell'intervallo di aggiornamento del box, l'ora in alto diventa arancio (passandoci sopra: «Dati di 40 minuti fa»). Tornando sulla finestra, o al risveglio del Mac, i box con i dati scaduti si aggiornano subito.

## Azioni sulle righe

Un box a tabella o a elenco può avere dei **pulsanti su ogni riga**, per esempio «Fatto», «+1h», «Apri»: chiamano uno strumento del server con i dati di quella riga (l'id del task, il nome…) e poi aggiornano il box. Si aggiungono dalla chat: «nel box dei task aggiungi un pulsante per segnarli fatti» o «un pulsante che registra un'ora sul task». Un'azione che apre solo un link (per esempio il task su Tracker) non chiama nulla.

Prima di eseguire, Skipper mostra lo strumento e i parametri e chiede conferma quando lo strumento può modificare dati o è su «Chiedi»; uno su «Mai» non parte. Nel menu del box, **Azioni** le elenca e le toglie. Anche il dettaglio della riga (clic sulla riga) mostra i pulsanti.

## Permessi

Accanto a ogni strumento, nel pannello **Strumenti**, c'è il suo permesso:

- **Sempre**: la chat, i box e le azioni lo usano senza chiedere;
- **Chiedi**: prima di usarlo compare una finestra con lo strumento e i parametri, da consentire o rifiutare (per la chat c'è anche «Da ora consenti sempre»); un box che lo usa non si aggiorna da solo;
- **Mai**: nessuno lo può usare da Skipper.

Il valore di partenza si sceglie per server in **Impostazioni → Server MCP**: **Tutto consentito** (come prima) o **Scritture con conferma**, che lascia libere le letture e chiede per gli strumenti che modificano. I permessi valgono per la chat della pagina, la chat dell'Assistente (⌘J), i box e le azioni; **non** per il Claude Code del terminale, che parla con il server direttamente.

## Registro

La linguetta **Registro**, accanto a Chat e Strumenti, elenca le chiamate a questo server fatte da Skipper, dalla più recente: strumento, origine (box, strumenti, azione, chat della pagina, chat ⌘J), ora, esito; un clic mostra parametri, errore e l'inizio della risposta. Si cerca per strumento, origine, parametri o errore; **Svuota** lo cancella. Le chiamate restano 90 giorni, con i segreti mascherati. Le chiamate del Claude Code del terminale non ci sono.
