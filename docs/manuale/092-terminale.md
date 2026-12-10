# Terminale

**Terminale** apre una shell sul server via SSH, come Terminal o iTerm: colori, `htop`, `vim`, `less`, autocompletamento con Tab, ⌃C per interrompere. Usa la stessa sessione SSH delle risorse del server, quindi non serve un secondo accesso, e lavori **come l'utente SSH**, con i suoi permessi.

Dove si trova:

- nella barra del server, accanto a **File** e **Host** (anche senza aprire un database);
- dal tasto destro sul server nella barra laterale (**Terminale**) o da ⌘K (**Terminale su …**).

Su un server di produzione Skipper chiede conferma la prima volta che apri un terminale in quella sessione.

## Più terminali, due alla volta

- **+** apre un altro terminale; le schede in alto mostrano lo stato (verde = connesso) e si rinominano con un doppio clic (il cursore è già alla fine del nome). Una scheda agganciata a una sessione [tmux](#tmux) creata a mano prende il nome della sessione. La **x** chiude il terminale e la sua shell, con conferma se è ancora attiva.
- **Tasto destro su una scheda**: Rinomina, **Duplica** (un nuovo terminale nella cartella in cui si trova la shell; se la scheda è in tmux, in una nuova sessione tmux), **Apri a destra** e **Apri sotto** (il terminale va in una colonna o in una riga di pannelli in più, fino a 3, e diventa il pannello attivo), **Nel pannello** (con la vista già divisa: il terminale va nel pannello scelto, e se era in un altro i due si scambiano), **Riapri l'ultimo chiuso** e Chiudi. Le schede si **riordinano trascinandole**; l'ordine resta anche riaprendo Skipper.
- **Riapri il terminale chiuso**: ⌘⇧T riapre l'ultimo terminale chiuso, con il suo nome e nella cartella in cui era (per la scheda attiva quella letta per ultima, altrimenti quella di partenza). È una shell nuova; una scheda in tmux si riaggancia alla sua sessione, se è ancora attiva sul server. Ricorda gli ultimi 10 chiusi finché Skipper resta aperto.
- **In corso e finito**: il pallino della scheda **pulsa in verde** mentre nel terminale c'è qualcosa in corso (una build, un deploy, un `tail -f`, Claude Code al lavoro). Quando finisce e non stai guardando quella scheda (o Skipper è in secondo piano), il pallino diventa **azzurro fisso** e la scheda si evidenzia; torna normale appena la apri o ci clicchi dentro, fino al prossimo lavoro. Skipper lo capisce dall'output: «in corso» vuol dire che arriva testo da almeno 2 secondi, «finito» che si è fermato da 1,5 secondi. L'eco di quello che scrivi non conta, e nemmeno un aggiornamento isolato come l'orologio di tmux. Un programma che aggiorna lo schermo di continuo (`top`, `htop`, `watch`) risulta sempre in corso. Se il lavoro è durato almeno **30 secondi** e Skipper è in secondo piano, arriva anche una **notifica del Mac** («Ha finito dopo 2 min 15 s»); si spegne con «Notifiche dal terminale» in [Impostazioni → Terminale](14-impostazioni.md#terminale).
- **Claude Code** (sul server o su questo Mac, anche dentro tmux) dice da sé quando lavora: il pallino pulsa per tutto il tempo in cui risponde, anche se sta pensando senza scrivere niente, e quando si ferma (ha finito o aspetta una tua risposta, per esempio un permesso) il pallino diventa azzurro e arriva la notifica del Mac con l'argomento della conversazione («Correzione dei test · dopo 2 min 5 s»), qualunque sia la durata. Non serve configurare niente sul server. Lo stesso vale per gli altri programmi che mostrano l'avanzamento nella scheda del terminale (sequenza OSC 9;4).
- **Da tastiera**: ⌘← e ⌘→ passano alla scheda precedente o successiva (in fondo si ricomincia dalla prima). Valgono mentre scrivi in un terminale: nell'editor in basso e nella ricerca ⌘← / ⌘→ restano inizio e fine riga. Con più terminali insieme la scheda cambia nel pannello attivo.
- **Dividi** mostra più terminali insieme, fino a 3 righe × 3 colonne: si apre una piccola tabella e, passando col mouse, scegli quante righe e colonne (2 affiancati, 3 uno sopra l'altro, 2 × 2…); va bene anche con le frecce e Invio. Il pulsante mostra poi il formato attuale («2×2»). I pannelli nuovi prendono le schede che non erano in vista, e se non bastano si aprono terminali nuovi. Anche dal tasto destro nel terminale (**Dividi…**) e da tastiera: <kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>1</kbd> un terminale, <kbd>2</kbd> due affiancati, <kbd>3</kbd> tre affiancati.
- Le linee tra i pannelli si trascinano; il doppio clic su una linea rimette le parti uguali. Le proporzioni si ricordano.
- Il pannello attivo è quello con il bordo azzurro: cliccando una scheda, quel terminale va nel pannello attivo (se era in un altro pannello, i due si scambiano). Sulle schede in vista c'è il numero del pannello. La casella in alto a sinistra della tabella (**Uno**) torna a un solo terminale. Chiudendo un terminale, al suo posto va una scheda non in vista; se non ce ne sono, una fila di pannelli si accorcia e in una griglia resta un pannello vuoto con **Nuovo terminale qui**.
- Passando ad altre risorse o ad altri server, i terminali restano aperti.

## Comodità

- **Chiudi il terminale**: ⌘W chiude il terminale in cui stai scrivendo (non dalla casella di ricerca né dall'editor), con la stessa conferma della × se la shell è ancora aperta (in tmux la sessione resta sul server). ⌃W resta alla shell, dove cancella la parola.
- **Cerca nell'output**: ⌘F (Invio / ⇧Invio per la successiva o la precedente, Esc per chiudere).
- **Dimensione del testo**: ⌘+ / ⌘− / ⌘0, o i pulsanti in alto a destra.
- **Copia e incolla**: selezionando il testo e premendo ⌘C; ⌘V incolla. ⌘K pulisce lo schermo. Con **Copia alla selezione** ([Impostazioni](14-impostazioni.md#terminale)) basta selezionare. Se un programma cattura il mouse (tmux con `mouse on`, Claude Code), seleziona tenendo premuto **Option**.
- <kbd>⌘</kbd> <kbd>A</kbd> seleziona tutto il testo del terminale, storico compreso.
- **Tasto destro** nel terminale: Copia, Incolla, Seleziona tutto, Cerca, Pulisci lo schermo, **Ridisegna** (se il terminale diventa nero o mostra caratteri a caso; se succede spesso, spegni l'**Accelerazione GPU** in [Impostazioni](14-impostazioni.md#terminale)), i **Comandi rapidi**, **Artisan**, **Mostra nei File**, **Carica file qui…**, nuovo terminale, Dividi… e Rinomina.
- **Incollare più righe in produzione** chiede conferma e mostra il testo: una shell esegue ogni riga appena la riceve.
- I **link** nell'output si aprono nel browser con un clic.
- **⌘clic sui percorsi**: tenendo premuto ⌘, i percorsi di file nell'output si sottolineano e un clic li apre nell'[editor](#modificare-un-file-dal-terminale) in basso, alla riga giusta se c'è: `/var/www/app/x.php:123`, `x.php(45)` e `x.php on line 12` degli stack trace PHP e Laravel, `src/main.ts:10:5`, `~/.bashrc`, `./deploy.sh`, `laravel.log`. I percorsi relativi partono dalla cartella della shell; una cartella si apre nei File. Funziona anche dentro tmux o Claude Code, che catturano il mouse. Un file che non esiste non viene creato: compare un avviso. Un percorso spezzato su due righe perché più largo del terminale non viene riconosciuto: allarga il pannello o rimpicciolisci il testo (⌘−).
- Se la connessione cade (Wi-Fi, Mac in stop, VPN), il terminale **si riconnette da solo** dopo 1, 2, 5 e 10 secondi; in fondo compare il conto alla rovescia con **Riconnetti ora** e **annulla**. Il testo già mostrato resta, e la nuova shell riparte nella stessa cartella iniziale (con [tmux](#tmux) ritrovi la sessione com'era). Si disattiva in Impostazioni → Terminale. Se la shell termina da sola (`exit`) non si riconnette.
- **Schede ricordate**: chiudendo e riaprendo Skipper, il Terminale dello stesso server riapre le schede con i loro nomi e le cartelle iniziali (se «Riapri la sessione precedente» è attivo). Sono shell nuove: i programmi che giravano non tornano, a meno di usare [tmux](#tmux).
- Font, colori, cursore, righe di cronologia e velocità della rotellina si scelgono in [Impostazioni → Terminale](14-impostazioni.md#terminale).
- **Righe lunghe tagliate** in `systemctl status` o `journalctl`: è il loro visualizzatore (`less -S`), che taglia le righe alla larghezza della finestra. Scorri di lato con ← e →, oppure aggiungi `--no-pager -l` (es. `sudo systemctl status nginx --no-pager -l`) per avere tutto il testo a capo.

## Claude Code e altri programmi moderni

Il terminale è pronto per Claude Code (`claude`) e per gli altri programmi a tutto schermo:

- **⇧ Invio** va a capo senza inviare, come **Option Invio**: utile per scrivere un messaggio su più righe a Claude Code.
- **Appunti dal server**: quando un programma copia (Claude Code, vim, tmux), il testo arriva negli appunti del Mac anche attraverso SSH (sequenza *OSC 52*). Il contrario non è permesso: un programma sul server non può leggere gli appunti del Mac.
- **Colori a 24 bit** (`COLORTERM=truecolor`), simboli ed emoji della larghezza giusta, disegno con la scheda grafica.
- **Agente con i dati**: il pulsante **Agente** avvia OpenCode, Codex o Claude Code con accesso in sola lettura a database, Redis, MQTT e InfluxDB del server, attraverso Skipper. Vedi [Agenti](103-agenti.md).
- **Option come Meta** è attivo: Option+lettera funziona come Alt per tmux, emacs e le scorciatoie di Claude Code; Option con numeri e simboli scrive il carattere (`~` con Option+5, `@` con Option+ò). Si cambia in [Impostazioni](14-impostazioni.md#terminale).

### Notifiche

Quando un programma suona il **campanello** o chiede una notifica (sequenze OSC 9 e OSC 777) e quel terminale non è davanti a te, Skipper:

- colora di **azzurro** il pallino e la scheda del terminale, come quando un lavoro è finito (vedi [Più terminali](#piu-terminali-due-alla-volta));
- manda una **notifica del Mac** se Skipper è in secondo piano (altrimenti un avviso in basso nella finestra).

Al massimo una ogni 10 secondi per terminale. Si disattivano in Impostazioni → Terminale → «Notifiche dal terminale».

**Claude Code** non serve configurarlo: Skipper capisce dal titolo che manda quando lavora e quando si ferma (vedi [Più terminali](#piu-terminali-due-alla-volta)). Per un comando lungo: `make deploy; printf '\a'`.

## Assistente nel terminale

Con il Claude Code del Mac (vedi [Assistente](104-assistente.md)):

- <kbd>⌘I</kbd> nel terminale (o tasto destro → **✨ Scrivi un comando…**) apre una riga in cima: descrivi cosa vuoi fare («i 10 file più grandi in /var/log», «riavvia il worker delle code») e premi Invio. Il comando viene **scritto** nel terminale **senza Invio**: lo leggi, lo correggi se serve e lo lanci tu. Su un server di produzione la riga ha il bordo rosso. Claude riceve host, sistema operativo, cartella corrente e le ultime righe del terminale (o il testo selezionato).
- Tasto destro → **✨ Spiega la selezione** o **✨ Spiega le ultime righe**: cosa fa un comando, cosa significa un errore e cosa fare, nel pannello dell'Assistente.

Prima di essere scritto, il comando proposto viene ripulito dai caratteri di controllo e dagli a capo finali, così non parte mai da solo. Una proposta su più righe non viene scritta ma mostrata nel pannello dell'Assistente, da copiare.

## tmux

Con **tmux** il terminale vive sul server: chiudendo la scheda, chiudendo Skipper o perdendo la connessione la sessione resta attiva con i programmi che ci girano (un `tail -f`, un deploy, **Claude Code** al lavoro), e riaprendo il terminale ci si ritrova dentro com'era.

- Il pulsante **tmux** nella barra del Terminale → **Nuovi terminali in tmux** lo attiva per questo server (il pulsante diventa verde). Vale per i terminali aperti da quel momento e resta su questo Mac. Per tutti i server: [Impostazioni → Terminale](14-impostazioni.md#terminale) → «tmux di partenza».
- Le schede in tmux hanno l'etichetta **tmux**. Chiuderle non chiede conferma: la sessione si **stacca** e resta sul server. Riaprendo Skipper, quando apri il Terminale di quel server si riaggancia da solo alle sue sessioni (serve «Riapri la sessione precedente» nelle Impostazioni; altrimenti usa il menu **tmux** → **Aggancia**).
- Ogni scheda ha la sua sessione, `skipper-<codice di questo Mac>-<server>-<numero>`: due colleghi con lo stesso utente SSH non finiscono nella stessa sessione. Fino alla versione 1.35 le sessioni si chiamavano `connector-…`: quelle ancora aperte sul server restano di Skipper e le schede salvate ci si riagganciano come prima. Un nuovo terminale in tmux prende il primo numero libero fra le schede aperte: se una sessione con quel numero è rimasta attiva sul server (scheda chiusa prima), ci si riaggancia.
- **Nuovo terminale in tmux con nome…** (nel menu **tmux**, o col tasto destro su un terminale fuori da tmux) apre una scheda in una sessione col nome che scegli, per esempio `deploy` (solo lettere, cifre, `-` e `_`). Skipper la imposta come le sue (rotellina, notifiche, `cedit`). Se una sessione con quel nome esiste già, propone di agganciarla.
- Il menu **tmux** elenca **tutte le sessioni** aperte sul server, anche quelle create a mano: **Aggancia** apre una scheda dentro quella sessione, **Rinomina la sessione…** le dà un nome nuovo (la scheda che ci sta dentro lo prende subito e lo ritrova riaprendo Skipper), **Termina la sessione…** la chiude con i suoi programmi (chiede conferma). **Rinomina la sessione…** c'è anche col tasto destro su un terminale in tmux → **tmux**. Una sessione di Skipper rinominata resta di Skipper: tiene le sue impostazioni automatiche.
- **Nome della scheda**: agganciando una sessione creata a mano la scheda prende il suo nome (per esempio `deploy`); se rinomini la sessione dentro tmux (`tmux rename-session`, o Prefisso `$`) la scheda la segue, e la ritrova con il nuovo nome anche riaprendo Skipper. Le sessioni di Skipper (`skipper-…`, o `connector-…` se create prima della 1.36) tengono il nome della scheda. Dopo che hai rinominato la scheda con un doppio clic il nome resta il tuo; rinominare la scheda non rinomina la sessione (per quello c'è **Rinomina la sessione…**).
- **Finestre**: sotto le schede, per il terminale attivo in tmux, una striscia mostra le finestre della sessione (numero, nome, ▦ con il numero di pannelli se è divisa). Un clic passa a quella finestra, **+** ne apre una nuova nella cartella del pannello attivo, doppio clic la rinomina, il tasto destro la rinomina o la chiude (con conferma: i programmi al suo interno vengono chiusi; chiudendo l'ultima si chiude la sessione). Si aggiorna da sola ogni pochi secondi e dopo ogni Invio.
- **Tasto destro su un terminale in tmux → tmux**: **Dividi accanto**, **Dividi sotto** (il nuovo pannello parte nella stessa cartella), **Zoom del pannello** (a tutta finestra e ritorno), **Nuova finestra**, **Stacca gli altri client** (gli altri terminali collegati alla stessa sessione, per esempio rimasti aperti su un altro computer: questa scheda resta collegata e tmux torna alla sua dimensione) e **Termina la sessione…**. Non serve ricordare i tasti di tmux.
- Se tmux non è installato sul server compare un avviso e si apre una shell normale: la scheda perde l'etichetta **tmux** e chiuderla torna a chiedere conferma. Si installa con `sudo apt install tmux`.
- Mostra nei File e il caricamento dei file usano la cartella del pannello tmux attivo.

**Impostazioni automatiche.** Nelle sue sessioni (`skipper-…` e le vecchie `connector-…`, quelle aperte con un nome scelto e quelle rinominate da Skipper, segnate con l'opzione tmux `@connector`) Skipper imposta da sé, a ogni apertura e riconnessione, senza toccare `~/.tmux.conf`:

- **mouse on**: la **rotellina** scorre la cronologia. Per selezionare il testo tieni premuto **Option** (anche per «Copia alla selezione»). Si disattiva in [Impostazioni → Terminale](14-impostazioni.md#terminale) → «Rotellina in tmux»: la sessione torna a usare l'impostazione di `~/.tmux.conf`.
- **allow-passthrough** su tutte le finestre, anche quelle aperte dopo: le **notifiche** dei programmi e `cedit` funzionano anche dentro tmux.

In ogni sessione agganciata, anche in quelle create a mano, Skipper accende **set-titles** (solo per quella sessione): tmux manda al terminale il nome della sessione e il titolo del programma che ci gira, così la scheda segue i cambi di nome e capisce quando Claude Code lavora. Se colleghi la stessa sessione da un altro terminale, il titolo della sua finestra sarà `tmux:<sessione>:<titolo>`.

Sono opzioni della sola sessione: le altre sessioni sul server (anche dei colleghi) e quelle create a mano non cambiano. Due impostazioni valgono invece per tutto tmux dell'utente e Skipper non le tocca: se le vuoi, aggiungile a `~/.tmux.conf` sul server.

```
set -g set-clipboard on                          # quello che copi in tmux arriva negli appunti del Mac
set -as terminal-features ',xterm-256color:RGB'  # colori a 24 bit
```

Per le sessioni create fuori da Skipper valgono le righe equivalenti: `set -g mouse on` e `set -g allow-passthrough on`.

## Comandi rapidi

**Comandi** elenca i comandi salvati: un clic li esegue nel terminale attivo, ⇧ clic li scrive senza premere Invio (per completarli o controllarli prima). Si lanciano anche da ⌘K, sotto «Comandi rapidi».

**Gestisci i comandi…** permette di aggiungerli, modificarli ed eliminarli, per il solo server o per tutti. `{app}` diventa il percorso dell'app Laravel del server, quindi `tail -f {app}/storage/logs/laravel.log` funziona su ogni cliente. Se il server ha più app, accanto ad **Artisan** compare il menu dell'app: `{app}`, Artisan e gli agenti avviati da questo terminale usano quella scelta. `{app:nome}` indica un'app precisa per nome (es. `{app:magazzino}`). `{{nome}}` è un valore che Skipper chiede ogni volta che lanci il comando: con `grep {{testo}} {app}/storage/logs/laravel.log | tail -20` compare un riquadro con il campo **testo**, e quello che scrivi arriva al comando come una sola parola, tra apici. È la stessa sintassi dei [comandi su più server](#comandi-su-piu-server) e delle [Procedure](0925-procedure.md). Ci sono degli esempi pronti da aggiungere con un clic: log Laravel, riavvio delle code, job falliti, spazio su disco, memoria, servizi SinLog.

## Artisan

Se il server ha il percorso app Laravel, **Artisan** (nel terminale, o **Artisan…** dalla sezione [Laravel](09-server-e-code.md#laravel), anche per le altre app del server) apre l'elenco dei comandi dell'applicazione, letto da `php artisan list` (anche quelli scritti per SinLog). Cerchi il comando, lo scegli e compili **argomenti** e **opzioni** in un piccolo form; in basso vedi il comando completo. **Esegui** lo lancia nel terminale attivo (in produzione chiede conferma), **Scrivi** lo scrive senza premere Invio, per completarlo o aggiungere `sudo -u www-data` davanti. Doppio clic esegue subito un comando senza argomenti obbligatori. L'elenco si legge una volta per sessione; la freccia lo rilegge.

**Tinker**, in cima all'elenco, apre la console PHP dell'app (`php artisan tinker`) nella sua cartella: per provare una query Eloquent o leggere una configurazione.

## File e terminale

- Dalla scheda **File**: il pulsante con l'icona del terminale, o il tasto destro → **Apri terminale in …**, apre un terminale già posizionato in quella cartella.
- Dal terminale: **Mostra nei File** apre nella scheda File la cartella in cui si trova la shell in quel momento.
- **Pannello File**: il pulsante **File** nella barra apre, a destra dei terminali, l'elenco dei file della cartella in cui si trova la shell. Segue i `cd` (si aggiorna dopo ogni Invio); con l'icona della catena si sgancia per navigare liberamente, e navigando a mano si sgancia da solo. La larghezza si regola trascinando il bordo sinistro e resta ricordata, come lo stato aperto o chiuso.
  - Clic su un file: si apre nell'[editor](#modificare-un-file-dal-terminale) in basso. Clic su una cartella: ci entra; **⌥ clic** fa `cd` nel terminale.
  - **Trascina** un file o una cartella su un terminale: il percorso viene scritto al prompt, senza Invio.
  - Tasto destro su un file: **Apri nell'editor**, **Segui nel terminale** (`tail -f`), **Apri con less**, **Scarica sul Mac…**, **Scrivi il percorso nel terminale**, **Copia il percorso**, **Mostra nei File**. Su una cartella: **Apri** e **Vai qui nel terminale** (`cd`). I comandi eseguiti chiedono conferma in produzione.
- Se la shell è in un repository git, nella barra compare il branch: un clic apre il pannello [Git](099-git.md) con changes, diff, history e branches.
- **Trascina dei file dal Finder** sul terminale (si evidenzia di azzurro): vengono caricati nella cartella in cui si trova la shell, e i loro nomi vengono scritti al prompt, senza Invio, pronti per il comando (`unzip `, `tar xf `…). Lo stesso con il tasto destro → **Carica file qui…**. Se un file esiste già Skipper chiede se sostituirlo, tenerli entrambi o saltarlo; in produzione chiede sempre conferma.

## Modificare un file dal terminale

Invece di `nano` o `micro` puoi aprire un file nell'**editor di Skipper**, lo stesso della scheda [File](091-file.md): colori della sintassi, ricerca, confronto, controllo che nessun altro l'abbia cambiato nel frattempo, conferma in produzione. L'editor si apre **in basso nel Terminale**, con la shell ancora visibile sopra. Il bordo superiore si trascina, ⌃⌘F lo porta a schermo intero, la × lo chiude (se ci sono modifiche non salvate chiede conferma).

Tre modi per aprirlo:

- **`cedit file`** nella shell, come faresti con `nano file`. Accetta percorsi relativi (`cedit .env`, `cedit config/app.php`) e più file (si apre l'ultimo). Se il file non esiste Skipper chiede se crearlo.
- **Tasto destro** su un percorso selezionato nell'output (di `ls`, `git status`, un errore PHP con `:riga`) → **Apri in modifica**.
- **Apri file…** nella barra del Terminale, o dal tasto destro: scrivi il percorso, che parte dalla cartella della shell.

`cedit` lo aggiunge Skipper da solo alle shell **bash** che apre: non scrive niente sul server. Non c'è:

- se sul server usi **zsh** o un'altra shell;
- dentro una sessione **tmux** avviata fuori da Skipper (o prima di questa versione).

In quei casi tasto destro → **Copia il comando cedit per ~/.bashrc**, incollalo in fondo a `~/.bashrc` (o `~/.zshrc`) sul server e apri un nuovo terminale. Dentro tmux serve anche `set -g allow-passthrough on` in `~/.tmux.conf` (vedi [tmux](#tmux)).

## Registrare la sessione

**Registra** salva tutto l'output del terminale attivo in un file di testo sul Mac, senza i codici dei colori, finché non premi **Ferma**. La scheda mostra **REC** mentre registra. È utile per allegare a un ticket quello che è stato fatto su un server.

## Comandi su più server

**Comandi su più server** (nella barra laterale o da ⌘K) esegue lo stesso comando via SSH su tutti i server scelti, 4 alla volta, e mostra per ognuno l'esito (✓ o ✗ con il codice di uscita), il tempo e l'output. Utile per esempio per controllare lo spazio su disco o i job falliti su tutti i clienti.

- A sinistra scegli i server: compaiono tutte le connessioni con SSH.
- **Comandi rapidi…** propone i comandi salvati per tutte le connessioni e gli esempi. Dalla finestra dei comandi rapidi del terminale, l'icona a pila su un comando apre questo strumento con il comando già scritto.
- `{app}` diventa il percorso dell'app Laravel di ogni connessione (l'app di serie del server); `{app:nome}` quello dell'app con quel nome. Sui server che non hanno un'app con quel nome il comando non parte e compare l'errore.
- `{{nome}}` crea un campo da compilare prima di eseguire. Il valore viene passato tra apici, come una sola parola, anche se contiene spazi o caratteri speciali. Esempio: `grep -c {{testo}} {app}/storage/logs/laravel.log`.
- Prima di eseguire Skipper mostra il comando e i server; se c'è almeno un server di produzione l'avviso è rosso.
- **tempo massimo** (da 15 secondi a 10 minuti): un comando che non finisce in tempo viene interrotto. I comandi che non finiscono mai da soli, come `tail -f`, vanno lanciati nel terminale.
- Gli esiti con errori sono aperti; gli altri si aprono con un clic. Di un output molto lungo si vede la fine.
- **Salva come procedura** trasforma il comando in una [procedura](0925-procedure.md) di un passo, salvata come bozza su questo Mac: ogni `{{nome}}` diventa un campo del modulo. Da lì la condividi con il team (**Condividi**) e puoi aggiungere passi, conferme e controlli.

## Runbook

I Runbook sono diventati [Procedure](0925-procedure.md): i runbook salvati si ritrovano lì come bozze. Vedi [Dai Runbook alle Procedure](0925-procedure.md#dai-runbook-alle-procedure).

## Produzione

Sulle connessioni di produzione il terminale ha il bordo rosso e il badge **PRODUZIONE**. La prima volta che lo apri in una sessione di Skipper viene chiesta una conferma, e anche i comandi rapidi chiedono conferma prima di partire, mostrando il comando. Quello che scrivi a mano invece parte subito, come in qualsiasi terminale.
