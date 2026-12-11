# Impostazioni

Le impostazioni si aprono con **⌘,**, dalla rotellina in fondo alla barra laterale o dalla palette (⌘K → «Impostazioni»). Valgono su questo Mac e si applicano subito, senza riavviare.

La pagina è una colonna di riquadri raggruppati per argomento. L'**indice a sinistra** porta alla sezione con un clic e, mentre scorri, evidenzia quella che stai guardando; si allarga o si stringe trascinandone il bordo (doppio clic per la larghezza iniziale). In una finestra stretta l'indice diventa una riga di pulsanti in alto. Le sezioni che su questo Mac non servono (Touch ID senza sensore) non compaiono. Nei riquadri con valori modificati, **Predefiniti** riporta quelli iniziali.

![Le impostazioni: l'indice a sinistra, aspetto, editor e avvio](img/impostazioni.jpg)

## Aspetto

- **Tema**: chiaro, scuro o come il Mac (lo stesso dei tre pulsanti in fondo alla barra laterale).
- **Zoom** di tutta l'interfaccia, dal 70% al 160%: − e + cambiano del 5%, oppure scegli una delle misure pronte (80%–140%). Si cambia anche con il pizzico sul trackpad.
- **Densità**: *Compatta* fa stare più righe nello schermo, *Comoda* dà più spazio a pulsanti e righe.
- **Colore di accento**: il colore della selezione, dei pulsanti principali e dei collegamenti (azzurro di partenza). Il rosso resta riservato alla produzione.
- **Carattere dell'interfaccia**: quello di sistema (SF Pro), arrotondato, con grazie o monospazio.

## Editor e tabelle

- **Carattere degli editor** e **dimensione**: per l'editor SQL, l'editor dei file e i valori lunghi delle tabelle.
- **A capo automatico nell'editor SQL**: le righe lunghe vanno a capo invece di scorrere in orizzontale.
- **Conteggio automatico delle righe**: le tabelle fino a questa dimensione (50 MB di partenza) mostrano il numero esatto di righe; quelle più grandi una stima, con il pulsante per contarle. 0 = mai.

## Avvio e comportamento

- **All'avvio mostra**: cosa c'è a sinistra e nelle schede a destra della [vista affiancata](01-introduzione.md#vista-affiancata) quando apri Skipper.
  - **Come alla chiusura** (predefinito): la pagina che avevi a sinistra (un server su una sua sezione, uno strumento, Questo Mac, una pagina web) e le schede di destra, nello stesso ordine. Tornano anche le [altre finestre](01-introduzione.md#piu-finestre) aperte quando sei uscito, ognuna com'era. Impostazioni e Guida non contano: resta la pagina di prima.
  - **Home**: la [Home](01-introduzione.md#home) (ricerca, problemi delle risorse monitorate, recenti); le schede di destra restano pronte e compaiono quando apri un server.
  - **Disposizione scelta**: sempre la stessa disposizione. Disponi le pagine come le vuoi (a sinistra e nelle schede di destra), poi premi **Usa la disposizione attuale**, qui o da ⌘K («Usa la disposizione attuale all'avvio»). Sotto vedi la pagina di sinistra e le schede di destra: le frecce le spostano, la ✕ ne toglie una, la stella sceglie quella in primo piano. All'avvio Skipper connette le risorse che la disposizione mostra; server e pagine web cancellati nel frattempo vengono saltati.
- **Mostra il tutorial delle novità dopo un aggiornamento**: alla prima apertura di una nuova versione si apre il [tutorial](01-introduzione.md#tutorial-delle-novita) con le sue novità. È la stessa scelta di «Non mostrare più» nel tutorial.
- **Riapri la sessione precedente**: all'avvio Skipper riapre le connessioni, le query e i terminali che erano aperti. Le pagine a sinistra e a destra le decide **All'avvio mostra**.
- **Spiega le analisi di Host prima di avviarle**: una casella per ogni analisi (CPU e memoria, Spazio su disco, Sistema, Diagnosi dei servizi). Spuntata, prima di partire compare il riquadro con cosa esegue sul server; senza spunta parte subito al clic. «Non chiedere più» nel riquadro toglie la spunta di quell'analisi. Vedi [Prima di avviare un'analisi](098-sistema-e-servizi.md#prima-di-avviare-un-analisi).
- **Repository git di altri utenti consentiti**: i repository che hai permesso di leggere al pannello Git anche se appartengono a un altro utente del server. **Revoca** li blocca di nuovo. Vedi [Repository di un altro utente](099-git.md#repository-di-un-altro-utente).
- **Niente maiuscole e correzioni automatiche**: nei campi di testo «sinlog» resta «sinlog», senza correzioni né sottolineature rosse. Disattivandolo vale quello che è impostato in macOS (Impostazioni di Sistema → Tastiera → Sorgenti di input → Modifica).

## Multitasking

- **Pagina Multitasking**: mostra [Multitasking](09376-multitasking.md) nella barra laterale e in ⌘K. Spenta (predefinito), non compare.
- **Server di sviluppo**: il server dove sviluppi i progetti. Skipper ci legge le sessioni tmux, i Claude Code e lo stato dei repository, e ci apre terminale e file dentro la pagina.
- **Apri Claude Code con il progetto**: aprendo un progetto, Skipper avvia `claude` nel suo terminale tmux. Accesa di serie. Vedi [Claude Code parte con il progetto](09376-multitasking.md#claude-code-parte-con-il-progetto).

## Attività in background

Qui trovi in un posto solo quello che Skipper fa da solo mentre è aperto, anche con la finestra chiusa, con quanto spesso gira e cosa costa. Spegni quello che non ti serve. Le stesse scelte restano anche nella pagina della funzione: cambiarle qui o là è la stessa cosa, e il link accanto a ogni voce porta lì.

- **Monitoraggio dei server**: ogni 5, 15 o 30 minuti si collega in SSH ai server e ai database monitorati (vedi [Dashboard](11-multi-cliente.md), dove si scelgono le risorse: link **Dashboard…**). **Spento** lo ferma.
- **Sincronizzazione del team**: c'è solo se fai parte di un team. Si collega in SSH all'archivio del team ogni **2**, **10** o **30 minuti**, oppure **A mano**: solo all'avvio, quando salvi un server o una connessione e quando premi **Sincronizza ora** nella barra laterale.
- **Ricerca aggiornamenti**: all'avvio e ogni ora legge l'ultima release su GitHub per vedere se c'è una versione nuova; vedi [Aggiornamenti](#aggiornamenti).
- **Widget della barra dei menu**: quanti sono accesi e ogni quanto si aggiornano. **Spegni tutti** li toglie dalla barra; per sceglierli uno per uno vai in [Barra dei menu](#barra-dei-menu).
- **Widget Claude**: lo accendi o lo spegni da qui; se è acceso, lancia `claude -p /usage` ogni 5 minuti e legge status.claude.com (vedi [Il widget Claude](#il-widget-claude)). C'è solo se il widget è disponibile su questo Mac.
- **Qualità della rete**: un ping ogni 10 secondi al router e a 1.1.1.1 (Cloudflare), per i quadratini del pannello Rete. Spenta di partenza. **Barra dei menu…** porta alle impostazioni dei widget.
- **IP pubblico nel pannello Rete**: chiesto ad api.ipify.org al massimo ogni 5 minuti e solo con il pannello aperto. Spento, il pannello scrive «spento nelle Impostazioni».
- **Avvisi delle connessioni**: lancia `nettop` ogni 10 secondi per avvisarti delle app che si collegano a host nuovi (vedi [Questo Mac](093-questo-mac.md); **Connessioni…** apre la pagina).
- **Calendario delle manutenzioni**: legge il calendario Google delle manutenzioni ogni 5 minuti. Si spegne togliendo il calendario nella sezione [Google](#google).
- **Tunnel accesi**: c'è solo mentre qualche [tunnel](0955-tunnel.md) è acceso, con i nomi e le porte. **Spegni tutti** li spegne. Senza connessioni un tunnel non consuma niente.

Con lo schermo bloccato le attività di questo Mac si fermano.

## Barra dei menu

Accanto all'icona di Skipper, nella barra dei menu in alto, puoi mostrare dei **widget** con i numeri di questo Mac, come fanno le app di monitoraggio di sistema. Ognuno è una voce a sé: cliccandolo si apre il suo **pannello**, con il grafico dell'ultima ora e i dettagli, che si aggiornano ogni secondo mentre è aperto. La sezione c'è solo su macOS.

Per stare stretti, i widget scrivono in piccolo su due righe: il nome sopra, centrato, e il valore sotto («CPU» / «23%»), o per la rete l'uscita sopra e l'arrivo sotto. Senza il nome, il valore sta su una riga sola. Le unità sono abbreviate: «212G» sono gigabyte liberi, «80K» e «1,2M» chilobyte e megabyte al secondo. La larghezza non cambia con i numeri, così le altre voci della barra non si spostano.

- **CPU**: grafico degli ultimi secondi e percentuale. Nel menu ci sono il carico medio (1, 5 e 15 minuti) e le cinque app che usano più CPU; i processi di un'app (per esempio gli «Helper» di Chrome) sono sommati.
- **Memoria**: un chip di memoria che si riempie dal basso con la memoria usata, calcolata come in Monitoraggio Attività (app, wired e compressa). Nel menu ci sono la pressione della memoria (normale, in attenzione, critica), lo swap e le cinque app più pesanti.
- **Rete**: velocità in uscita (▲, sopra) e in arrivo (▼, sotto). L'icona sono due frecce: quella in su (rossa) si riempie mentre il Mac invia dati, quella in giù (blu) mentre ne riceve; vuote, la rete è ferma (sotto i 5 KB/s). Nel menu ci sono il totale da quando Skipper è aperto e gli indirizzi delle interfacce attive (quella di NetBird è indicata).
- **Disco**: lo spazio libero del disco di avvio, con una torta della parte usata. Nel menu ci sono tutti i volumi (anche i dischi esterni) e la velocità di lettura e scrittura.
- **Batteria**: carica e, nel menu, stato, autonomia (o tempo alla carica completa) e alimentazione. Sui Mac senza batteria non compare.
- **Claude**: quanto hai usato del tuo abbonamento Claude (Pro, Max, Team o Enterprise). L'icona sono due pillole una sopra l'altra: sopra la **sessione di 5 ore**, sotto la **settimana**, ciascuna verde, arancione o rossa secondo quanto è piena. Come valore, la più piena delle due. Vedi [Il widget Claude](#il-widget-claude).

Per ogni widget scegli:

- cosa mostrare, accendendo o spegnendo **Grafico** (il grafico o l'icona), **Nome** (il nome in piccolo; per la rete le frecce ▲▼ davanti ai numeri) e **Valore** (il numero), in qualsiasi combinazione: almeno uno resta acceso;
- la **soglia** oltre la quale diventa rosso (la CPU, la memoria e il disco usato sopra il 90%; la batteria sotto il 20%, solo se non è collegata; Claude sopra l'80%, con anche una notifica). Lasciala vuota per non farlo diventare mai rosso.

**Colori**: le barre della CPU sono verdi, arancioni o rosse secondo il carico, la memoria segue la pressione, la rete è blu (arrivo) e rossa (uscita), il disco blu e la batteria verde (arancione quando è bassa). Sulla barra scura i colori sono più chiari e su quella chiara più intensi, così si vedono su entrambe. Il testo e i contorni dei widget sono sempre pieni, neri su una barra chiara e bianchi su una scura:

- **Automatici** (di partenza): Skipper chiede a macOS se la barra è chiara o scura e lo ricontrolla più volte al secondo, perché la barra cambia tinta secondo la finestra o la pagina che ci sta sotto: i widget cambiano insieme alle icone di sistema. Con un monitor esterno ogni schermo ha la sua barra: se una è chiara e l'altra scura (per esempio un'app scura a tutto schermo sul monitor), i widget restano a colori e su ogni barra compare la versione giusta, con il testo nero sulla barra chiara e bianco su quella scura. Se hai scelto un tema chiaro o scuro per Skipper invece di «Sistema», segue la modalità scura di macOS. Se non riesce a capirlo, i widget restano in bianco e nero e qui compare un avviso.
- **Barra chiara** o **Barra scura**: lo scegli tu, se in automatico il testo non si legge.
- **Bianco e nero**: come le icone di sistema, che macOS colora da solo; diventano rossi solo oltre la soglia.

Le frecce a sinistra spostano un widget più a sinistra o più a destra nella barra. Se macOS li rimette in un altro ordine, puoi trascinarli tenendo premuto ⌘.

**Se un widget attivo non si vede**: può darsi che la barra sia piena. macOS nasconde senza avvisare le voci che non ci stanno, comprese quelle che finirebbero dietro la tacca della fotocamera dei MacBook. Spegni qualche widget o qualche sua parte, oppure togli altre icone dalla barra. Se un widget non si è proprio potuto creare, qui compare un avviso con il motivo. Sotto l'elenco, **Posizione nella barra** riporta dove macOS dice di aver messo ogni widget: un widget con una posizione fuori dallo schermo è nascosto.

**Aggiorna ogni** 1, 2 o 5 secondi: 2 di partenza; con un pannello aperto, ogni secondo. I numeri vengono letti direttamente dal sistema, senza lanciare comandi, così il consumo resta minimo. Con lo schermo bloccato i widget si fermano.

**Resta nella barra dei menu** è la stessa opzione della Dashboard: chiudendo la finestra, Skipper resta aperto con l'icona, i widget, il monitoraggio e gli agenti (⌘Q per uscire).

### Il widget Claude

Il widget Claude non misura questo Mac: chiede a **Claude Code** i limiti del tuo abbonamento, gli stessi che vedi scrivendo `/usage` in Claude Code. Serve quindi Claude Code installato su questo Mac e collegato al tuo account (in un Terminale: `claude`, poi il login). Skipper lancia `claude -p /usage` ogni 5 minuti (ogni minuto con il pannello aperto): è un comando locale di Claude Code, non manda richieste al modello e non consuma l'abbonamento. Il login resta di Claude Code, che lo rinnova da solo: Skipper non legge né conserva il token.

Il pannello mostra:

- il **piano** e l'organizzazione dell'account (da `claude auth status`);
- una barra per ogni limite: **Sessione (5 ore)**, **Settimana, tutti i modelli** e, se c'è, la settimana di un modello, ciascuna con la percentuale usata e quando si azzera («tra 2 h 13 min · alle 18:20»);
- **Attività di Claude Code su questo Mac**: richieste e sessioni delle ultime 24 ore e degli ultimi 7 giorni, le skill e i subagent che pesano di più e, aprendo la voce, i consigli di Claude Code su cosa consuma (in inglese, come li scrive Claude Code). Riguarda solo le sessioni di questo Mac, mentre i limiti sono quelli dell'account;
- lo **Stato dei servizi Anthropic**, da status.claude.com: i servizi non funzionanti e gli incidenti aperti (cliccandone uno si apre la sua pagina).

**Aggiorna** rilegge subito. Se Claude Code non c'è o non è collegato, il pannello lo dice e Skipper riprova ogni 15 minuti. Il testo di `/usage` è fatto per le persone e può cambiare con gli aggiornamenti di Claude Code: se Skipper non trova più i limiti, il pannello mostra la risposta così com'è.

Quando la sessione o la settimana supera la **soglia** (80% di partenza) il widget diventa rosso e arriva una notifica, una sola volta per periodo; quando il limite si azzera arriva una notifica di ripristino. Il widget diventa rosso anche durante un'interruzione grave dei servizi Anthropic.

Con il plugin di [Accesso da Claude Code](103-agenti.md#sessioni-di-claude-code) installato, il widget scrive **1 ATTESA**, **2 ATTESA**… al posto di CLAUDE finché ci sono sessioni di Claude Code che aspettano un tuo permesso.

### Il pannello di un widget

Un clic su un widget apre sotto di esso un pannello; si chiude cliccando altrove, premendo Esc o cliccando di nuovo il widget. In alto c'è il valore attuale e la scelta del periodo del grafico: **1 min**, **10 min** o **1 h** (Skipper ricorda l'ultima scelta). Passando col mouse sul grafico leggi l'ora e i valori in quel momento. Skipper tiene l'ultima ora dei widget accesi anche a pannello chiuso; dove il grafico si interrompe i numeri non c'erano, per esempio con lo schermo bloccato.

- **CPU**: il grafico divide il tempo dell'utente (le app) da quello del sistema, uno sopra l'altro; sotto ci sono il carico medio, da quanto tempo il Mac è acceso, una colonnina per ogni core (sui Mac con chip Apple anche quanti sono di tipo performance ed efficienza) e le app che usano più CPU.
- **Memoria**: il grafico della memoria usata, la pressione (con un simbolo quando è in attenzione o critica), lo swap, una barra che divide la memoria come Monitoraggio Attività e le app che usano più memoria. Nella barra: **App** (la memoria delle app), **Wired** (del sistema, non si può comprimere né spostare su disco), **Compressa**, **File in cache** (file letti di recente, che macOS riprende subito se serve) e **Libera**. App, wired e compressa insieme fanno la memoria usata.
- **Rete**: l'arrivo sopra la linea dello zero e l'uscita sotto, sulla stessa scala; il picco del periodo scelto, il totale da quando Skipper è aperto, le app che usano più rete in quel momento e gli indirizzi delle interfacce (NetBird segnato). Il traffico di **NetBird** comprende anche quello delle altre app che passa nella VPN, quindi viene contato due volte. In **Router e Internet** ci sono l'indirizzo del router, quanto ci mette a rispondere (un ping ogni 2 secondi, con il grafico dell'ultimo minuto: se il Wi-Fi è disturbato si vedono i picchi) e l'**IP pubblico**, cioè l'indirizzo con cui ti vedono i siti. Per saperlo Skipper lo chiede ad api.ipify.org, al massimo ogni 5 minuti e solo con il pannello aperto; la richiesta non contiene altro. App, router e IP si leggono solo mentre il pannello della rete è aperto. Con la **qualità della rete** accesa (in [Attività in background](#attivita-in-background)), sotto il grafico ci sono due righe di quadratini: l'**ultima ora**, un quadratino per minuto, e le **ultime 24 ore**, uno per mezz'ora, con i più vecchi a sinistra. Ogni 10 secondi Skipper fa un ping al router e uno a Internet (1.1.1.1). **Verde**: tutto a posto. **Giallo**: al limite, cioè qualche ping perso o risposte lente (router oltre 30 ms, Internet oltre 80 ms). **Rosso**: rallentamento forte, cioè più di un ping su cinque perso o risposte molto lente (router oltre 150 ms, Internet oltre 300 ms). **Grigio**: nessun dato, per esempio con il Mac addormentato o lo schermo bloccato. Una mezz'ora è rossa con almeno due minuti rossi e gialla con un minuto rosso o tre gialli. Passando sopra un quadratino leggi l'ora, i tempi e la causa: **Wi-Fi o rete locale** quando rallenta già il router, **linea Internet** quando il router va bene e Internet no. Sotto c'è l'ora dell'ultimo rallentamento forte. I minuti restano anche chiudendo Skipper. Se la tua rete blocca i ping verso Internet, dopo un'ora Skipper se ne accorge e valuta solo il router. Mentre la rete è lenta, le frecce del widget **Rete** diventano tutte e due arancioni (al limite) o rosse (lenta); in «Bianco e nero» il widget diventa rosso.
- **Disco**: lettura sopra e scrittura sotto, il picco del periodo, ogni volume con una barra dello spazio usato e lo spazio libero, e le app che in quel momento leggono e scrivono di più, con la velocità di ciascuna. Le app si leggono solo mentre il pannello del disco è aperto.
- **Batteria**: il grafico della carica, lo stato, l'autonomia e l'alimentazione.

In fondo al pannello, **Apri CPU e memoria per app…**, **Apri Spazio su disco…**, **Apri Connessioni…** e **Apri Host di Questo Mac…** portano alla pagina corrispondente di [Questo Mac](093-questo-mac.md); **Impostazioni della barra dei menu…** riporta qui. Anche un clic su un'app o su un volume porta alla pagina relativa. Il pulsante **Prova** accanto a ogni widget, qui nelle impostazioni, apre il suo pannello al centro dello schermo.

## Aggiornamenti

In alto c'è la versione di Skipper che stai usando, con l'ora dell'ultima ricerca e il risultato: **Skipper è aggiornato**, oppure la versione nuova disponibile con **Installa…**, che apre la finestra con le novità. Se la versione è già stata scaricata, lo dice. **Cerca ora** controlla subito.

- **Cerca aggiornamenti da solo**: all'avvio e poi ogni ora (acceso di partenza). Con una versione nuova compare l'avviso in fondo alla barra laterale. Se la finestra è chiusa o dietro altre app, arriva anche una notifica, una sola volta per versione.
- **Scarica da solo le nuove versioni**: trovata una versione nuova, la scarica in background senza installarla, così l'aggiornamento è immediato (acceso di partenza).
- **Versione saltata**: compare dopo aver scelto **Salta questa versione** nella finestra dell'aggiornamento. **Annulla** la fa annunciare di nuovo.

Gli aggiornamenti arrivano dalle release del progetto su GitHub e sono firmati: Skipper installa solo quelli firmati con la chiave del progetto. Come si installa una versione nuova è spiegato in [Installazione](015-installazione.md#aggiornare).

## Terminale

- **Carattere** e **dimensione**: i caratteri dell'elenco vanno installati sul Mac (per esempio JetBrains Mono o una *Nerd Font* per i simboli dei prompt); se manca si usa SF Mono. ⌘+ e ⌘− nel terminale ingrandiscono partendo da questa dimensione.
- **Colori**: *Automatico* segue il tema chiaro o scuro dell'app; in alternativa Solarized, Dracula, One Dark, Nord e GitHub. L'anteprima mostra prompt, errori e avvisi con i colori scelti.
- **Cursore**: blocco, barra o sottolineato, e se lampeggia.
- **Righe di cronologia**: quante righe si possono rileggere scorrendo in su (10.000 di partenza).
- **Velocità della rotellina**: quanto scorre il terminale con la rotellina o il trackpad (1,5× di partenza; Normale, 2× o 3×). Vale subito, anche dentro tmux, Claude Code, less e vim. Nella shell normale, con Option premuto scorre 5 volte più veloce; in tmux e Claude Code no, perché lì Option serve a selezionare il testo e la rotellina non arriva al programma.
- **Copia alla selezione**: il testo selezionato col mouse va subito negli appunti, come in molti terminali Linux.
- **Accelerazione GPU**: i terminali sono disegnati con la scheda grafica (WebGL), più fluidi con molto output. Se un terminale diventa nero o mostra caratteri a caso e **Ridisegna** (tasto destro) non basta, spegnila: vale subito anche per i terminali aperti.
- **Option come Meta**: attivo (di partenza) Option+**lettera** funziona come Alt per tmux, emacs e le scorciatoie di Claude Code, mentre Option con numeri e simboli scrive il carattere della tastiera (con la tastiera italiana `~` è Option+5, `@` Option+ò, `#` Option+à, `[` `]` Option+è e Option++). Disattivato, Option scrive sempre i caratteri speciali come nel resto del Mac (anche € con Option+e).
- **tmux di partenza**: i nuovi terminali di tutti i server si aprono in una sessione tmux che sopravvive alla chiusura; ogni server può fare diversamente dal pulsante **tmux** del Terminale. Vedi [tmux](092-terminale.md#tmux).
- **Rotellina in tmux**: riguarda solo i terminali in tmux. tmux disegna tutto lui, quindi il terminale non ha una cronologia da scorrere: attiva (di partenza), Skipper mette `mouse on` nelle sue sessioni e la rotellina scorre l'output passato dentro tmux (Esc o `q` per tornare in fondo); per selezionare il testo si tiene premuto Option. Disattivata, vale quello che dice `~/.tmux.conf` sul server: di solito la rotellina richiama i comandi precedenti, come ↑ e ↓. Non cambia la velocità (per quella c'è **Velocità della rotellina**). Si applica alla prossima apertura o riconnessione del terminale.
- **Riconnessione automatica**: se la connessione cade il terminale si riconnette da solo.
- **Notifiche dal terminale**: campanello e notifiche dei programmi, Claude Code che si ferma, e la notifica del Mac quando un lavoro di almeno 30 secondi finisce con Skipper in secondo piano. Vedi [Notifiche](092-terminale.md#notifiche).

## Notifiche

**Notifiche ntfy**: server, token (nel portachiavi), «Questo Mac pubblica su ntfy», gli eventi da pubblicare e **Invia prova**. Vedi [ntfy](11-multi-cliente.md#ntfy). Valgono solo per questo Mac; i topic ntfy di ogni server invece stanno nel server e passano ai colleghi.

**Google Chat**: gli stessi allarmi nello spazio di Google Chat di ogni workspace (webhook nel portachiavi), con uno spazio predefinito e **Prova**. Spiegato in [Google Chat](11-multi-cliente.md#google-chat).

## Rete

**NetBird**: lo stato del **client di questo Mac** (con **Aggiorna**), poi indirizzo dell'API e token personale (nel portachiavi), per riconoscere un server offline su NetBird o col login scaduto. Vedi [NetBird](11-multi-cliente.md#netbird). Vale solo per questo Mac.

## Sicurezza

### Touch ID

**Blocca Skipper con Touch ID**: la finestra si copre all'avvio e quando lo schermo del Mac si blocca, e si sblocca con Touch ID. Il monitoraggio e gli agenti continuano a lavorare. Per disattivarlo serve Touch ID. Solo su questo Mac; dettagli in [Touch ID](12-sicurezza.md#touch-id).

### Password

- **Proponi di salvare le password nelle pagine web**: quando accedi a un sito in una pagina web compare «Salvare la password?».
- **Dopo Touch ID restano sbloccate per**: quanto restano sbloccate le password dopo Touch ID (da «Chiedi ogni volta» a 60 minuti; 5 di solito). Si richiudono comunque quando blocchi lo schermo.
- **Siti per cui non chiedere**: quelli scelti con «Mai per questo sito»; un clic su un sito lo toglie.

Vale solo per questo Mac. Vedi [Password](0936-password.md).

## Assistente

**Assistente** riguarda i pulsanti ✨, <kbd>⌘I</kbd> e la chat <kbd>⌘J</kbd>, che usano il Claude Code del Mac (spento, spariscono tutti): versione trovata, pulsanti accesi o spenti, modello (Sonnet, Haiku, Opus o quello di Claude Code), mascheramento dei dati personali. Spiegato in [Assistente → Impostazioni](104-assistente.md#impostazioni). Vale solo per questo Mac.

**Server MCP** elenca gli altri server MCP (per esempio il gestionale dei task) che la chat e [Servizi MCP](0938-servizi-mcp.md) possono usare: **Importa da Claude Code**, **Nuovo**, **JSON**, **Prova**, **Togli**. Spiegato in [Assistente → Server MCP](104-assistente.md#server-mcp).

**Ore lavorate** imposta l'orario di lavoro, dove lavora Claude Code e il **Riepilogo a fine giornata** per le ore che Claude ti propone di registrare: vedi [Ore lavorate](0939-ore-lavorate.md#impostazioni).

## Agenti

Gli [agenti](103-agenti.md) lavorano sui server; qui ci sono le impostazioni che non dipendono dal singolo server.

### Accesso da Claude Code

**Strumenti di Skipper in Claude Code** permette al Claude Code dei tuoi progetti di rispondere sull'uso di Skipper, leggere i server attraverso Skipper in sola lettura, usare le Note e passarti query, comandi e testi aprendoli in Skipper. Ci sono la porta su `127.0.0.1`, **Aggiungi a Claude Code** (installa il plugin `skipper`), **Copia il comando**, **Rigenera** il token **Vede cosa hai aperto** (spento di serie), che fa leggere a Claude Code cosa hai in primo piano, i terminali aperti e i Testi, con i dati personali mascherati, **Propone modifiche** (spento di serie): SQL, Redis, file dell'applicazione e API che scrivono, ognuna approvata da te in Skipper. C'è poi **Procedure** (spento di serie): le procedure di Skipper, eseguite come un lotto che approvi. Infine **Controllo dei comandi di produzione** (acceso di serie): con il plugin installato, i comandi `ssh`, `scp`, `rsync` e `sftp` di Claude Code verso un server di produzione aspettano che tu li consenta in Skipper ([Controllo dei comandi di produzione](103-agenti.md#controllo-dei-comandi-di-produzione)). Spiegato in [Agenti → Accesso da Claude Code](103-agenti.md#accesso-da-claude-code). **Vede cosa hai aperto** e **Procedure** valgono anche per la [chat dell'Assistente](104-assistente.md#proposte-e-approvazioni). Vale solo per questo Mac.

### Modalità brave

Le impostazioni della modalità brave (Touch ID, durate, approvazione automatica, elenchi di comandi) sono spiegate in [Agenti → Impostazioni della modalità brave](103-agenti.md#impostazioni-della-modalita-brave). Valgono solo per questo Mac.

## Google

**Collega account Google** dà a Skipper la lettura della posta del tuo account Google Workspace, per creare un'indagine da una mail con **Da Gmail…**, e i calendari. Con il calendario scegli il **Calendario delle manutenzioni** ([Manutenzione dal calendario](11-multi-cliente.md#manutenzione-dal-calendario)), il **Calendario degli interventi** con sudo senza password ([Interventi nel calendario](103-agenti.md#interventi-nel-calendario), **da solo** lo accende o spegne) e i calendari degli **Impegni nella Home**. **Scollega** toglie il permesso, anche presso Google. **Client OAuth** è il client del progetto Google Cloud della tua organizzazione (ID e secret): si inserisce qui solo se non è già incluso in Skipper. Spiegato in [Agenti → Da Gmail](103-agenti.md#da-gmail). Vale solo per questo Mac.

**Ripulisci le mail con Claude** (con l'account collegato, accesa): quando prendi una mail per un'indagine, Claude scarta le immagini che non servono (loghi, icone, firme grafiche) e toglie la firma da ogni messaggio; si sceglie anche il modello. Spiegato in [Agenti → Da Gmail](103-agenti.md#da-gmail).

**Richieste da helpdesk** (con l'account collegato): **attive** fa guardare a Skipper, ogni 2 minuti, le mail arrivate all'indirizzo del gruppo, da scrivere nel campo accanto (per esempio `helpdesk@example.com`; non c'è un indirizzo predefinito), e Claude riconosce le richieste di assistenza. **Modello della classifica**: Haiku basta. Spiegato in [Agenti → Richieste da helpdesk](103-agenti.md#richieste-da-helpdesk).

## Backup e migrazione

Per passare a un **nuovo Mac** (o tenere una copia di sicurezza) Skipper mette tutto in un solo file `.skipper-backup`, cifrato con una passphrase che scegli tu.

**Cosa contiene**: server e risorse (con tunnel, workspace, colori, note), pagine web, voci di [Password](0936-password.md), [note](0937-note.md), [notizie](09375-notizie.md) (categorie, notizie degli ultimi 30 giorni e salvate, specchietti), query salvate, profili di copia, comandi rapidi, richieste e ambienti delle [API](094-api.md), bozze delle [procedure](0925-procedure.md) non ancora pubblicate, testi non salvati, tutte le impostazioni (monitoraggio, notifiche, barra dei menu, team, modalità brave…) e le preferenze dell'interfaccia (tema, ordine degli strumenti, [Fissati](01-introduzione.md#fissati), larghezze dei pannelli). Ci sono anche **tutte le password e i token**: password dei database, segreti SSH e sudo, chiave del team, token di ntfy e NetBird, accesso a Google.

**Cosa non contiene**: lo storico (query eseguite, chiamate API, esecuzioni delle procedure, indagini, registro produzione), i dati di monitoraggio e di rete raccolti su questo Mac, i cookie delle pagine web, le schede aperte. Nemmeno i **file delle chiavi SSH** (`~/.ssh/…`): copiali tu sul nuovo Mac nello stesso percorso.

### Esportare

**Esporta…** chiede la passphrase due volte (almeno 10 caratteri), dove salvare il file e Touch ID (o la password del Mac), perché il file contiene tutte le password. Senza la passphrase il backup non si apre in nessun modo: tienila in un posto sicuro. Alla fine vedi quanti server, risorse e segreti ha esportato; se qualcosa servirà anche sul nuovo Mac (per esempio una chiave SSH) compare un avviso.

### Ripristinare sul nuovo Mac

1. Installa Skipper sul nuovo Mac e aprilo.
2. Copia i file delle chiavi SSH nello stesso percorso dell'altro Mac (di solito `~/.ssh`).
3. **Impostazioni → Backup e migrazione → Ripristina…**: scegli il file e scrivi la passphrase.
4. Skipper mostra cosa contiene il backup e cosa manca su questo Mac (chiavi SSH, file SQLite, cartella delle procedure). Con **Sostituisci e riavvia** tutti i dati di Skipper di questo Mac vengono **sostituiti** da quelli del backup, e Skipper si riavvia.

Dopo il riavvio:

- nelle **pagine web** si accede di nuovo;
- il **blocco della rete**, se lo usi, va riapplicato (richiede la password del Mac);
- alla prima connessione a ogni server Skipper chiede di confermarne l'**impronta SSH**, come la prima volta;
- le **procedure** del team si scaricano di nuovo dal repository alla prima apertura.

I dati sostituiti non vanno persi subito: restano come `connector.db.pre-restore` e `secrets.vault.pre-restore` nella cartella dei dati di Skipper (`~/Library/Application Support/it.sintattica.connector`). Un backup creato con una versione di Skipper più recente non si ripristina: aggiorna prima Skipper.

## Diagnostica

Quando qualcosa non va e il messaggio d'errore non basta, i **log di diagnostica** registrano in un file quello che Skipper fa: pagine web aperte, navigazioni, finestre nuove e download, connessioni, attività in background, errori dell'interfaccia e messaggi di errore. Sono **spenti di default** e valgono solo per questo Mac.

1. Accendi **Registra i log di diagnostica** (resta acceso anche dopo un riavvio, finché non lo spegni).
2. Ripeti l'operazione che non funziona.
3. **Esporta per l'assistenza** copia i log in un file `skipper-log-AAAA-MM-GG-HHMM.txt` nella cartella **Download** e lo mostra nel Finder: mandalo a chi ti aiuta, con due righe su cosa stavi facendo.
4. Spegni i log quando hai finito.

Nei log non ci sono password né token: degli indirizzi restano il sito, il percorso e i nomi dei parametri, mai i valori. Ci sono però nomi di host, percorsi dei file e testo degli errori: dai un'occhiata al file prima di mandarlo fuori dall'azienda. Il file sta in `~/Library/Logs/it.sintattica.connector/skipper.log` (**Mostra nel Finder**); oltre i 5 MB ricomincia tenendo una sola copia precedente, quindi non occupa più di circa 10 MB. **Svuota** lo cancella.
