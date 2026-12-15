# Assistente

L'**Assistente** usa il **Claude Code installato su questo Mac** in due modi:

- i pulsanti ✨ viola nei punti in cui serve (messaggio di un commit, revisione, query, terminale, log): fanno una sola cosa, ricevono solo il testo che serve, rispondono e si fermano. Claude **non ha strumenti** e non esegue niente: quello che propone viene scritto al posto giusto, e lo usi tu;
- la [chat](#chat) a destra (<kbd>⌘J</kbd>), per chiedere qualsiasi cosa: sui server e sui dati dei clienti, su come si usa Skipper, su quello che hai davanti. Qui Claude usa gli strumenti di Skipper, con le regole spiegate sotto.

### Assistente o agente?

| | Assistente | Agente |
|---|---|---|
| Cos'è | il Claude Code del Mac usato da dentro Skipper | un programma (OpenCode, Codex o Claude Code) che lavora su un server |
| Dove si apre | i pulsanti ✨, <kbd>⌘I</kbd>, la chat <kbd>⌘J</kbd> | il pulsante **Agente** del terminale, **Nuova indagine**, **Agente su tutti i server**, la modalità brave |
| Esegue? | i ✨ no: scrivono e propongono; la chat legge e ogni modifica o comando aspetta la tua approvazione | legge con gli strumenti di Skipper; le modifiche sono proposte da approvare (in modalità brave, anche `sudo`) |
| Per cosa | una domanda, una spiegazione, una query o un comando da scrivere | un lavoro lungo su un server: una segnalazione da capire, un intervento |

L'[accesso degli agenti](103-agenti.md#attivare-l-accesso) di un server vale anche per la chat dell'Assistente: senza, la chat non legge quel server.

## Requisiti

- Claude Code installato sul Mac (il comando `claude`, da [claude.ai/code](https://claude.ai/code)) e collegato al tuo account. Skipper lo cerca con il `PATH` della shell di login, nelle cartelle dove di solito si installa (`~/.local/bin`, `~/.claude/local`, npm, nvm, bun, volta, Homebrew) e, se ancora manca, con il `PATH` di `~/.zshrc`. Se la chat dice «Claude Code non è installato su questo Mac», apri un terminale e prova `which claude`: se lo trova in un'altra cartella, aggiungila al `PATH` in `~/.zprofile` e riavvia Skipper.
- Se Claude Code manca, i pulsanti ✨ restano grigi e il suggerimento dice perché. Dopo averlo installato, **Impostazioni → Assistente → Cerca di nuovo**.

## Cosa viene mandato

La prima volta Skipper chiede conferma e spiega cosa viene mandato. Ogni richiesta manda a Claude Code, e quindi ad Anthropic con il tuo account, **solo il testo necessario**:

- per il commit e la revisione, i diff dei file del commit e i messaggi degli ultimi commit (per imitarne lingua e stile);
- per spiegare un commit, il suo messaggio e il suo diff;
- per il terminale, host, sistema, cartella corrente e le ultime righe (o la selezione);
- per i log, le righe mostrate (al massimo 400) o l'eccezione e l'inizio del payload di un job fallito;
- nella chat, quello che Claude legge con gli strumenti (vedi [Chat](#chat)): i dati personali tornano mascherati come per gli agenti;
- per gli specchietti delle [Notizie](09375-notizie.md#specchietti-di-claude) e per **Per rilevanza**, titoli, abstract, testate e link delle notizie e quello che hai scritto in **Cosa ti interessa**; per **Riassumi in italiano**, il testo dell'articolo (o titolo e abstract); per [Ripulisci](09375-notizie.md#ripulisci-con-claude), titolo e testo dell'articolo (anche da solo, a ogni articolo aperto, se scegli «sempre»). Lo [specchietto del mattino](09375-notizie.md#specchietto-del-mattino), se lo accendi, manda le stesse cose da solo, all'ora scelta;
- per le query, il tipo di database, le tabelle con le loro colonne, la query e l'errore o il piano, mai le righe delle tabelle.
- per i suggerimenti e l'Intervista dei [Prompt](09376-multitasking.md#prompt), il testo del prompt e, del progetto, nome, branch, file modificati, ultimi commit e `CLAUDE.md`.

Alcune protezioni sono sempre attive:

- Il **contenuto dei file con segreti** (`.env`, chiavi, `auth.json`, la cache della configurazione di Laravel, `deploy.php`…) non viene mai mandato: nel diff resta solo il nome del file.
- Con **Maschera i dati personali** (attiva di base), e-mail, telefoni, codici fiscali e IBAN diventano `•••`.
- Se hai escluso una risorsa dagli agenti (l'icona del robot nella **Panoramica** del server), anche l'Assistente è spento lì.
- Sui file in conflitto che contengono segreti l'Assistente non propone risoluzioni: si sistemano nell'editor.
- Claude Code parte in una cartella vuota, senza server MCP e senza leggere i file di impostazioni (né quelli dei progetti né i tuoi), e la richiesta non finisce nella cronologia delle sessioni di Claude Code.

Un testo oltre 100 KB viene tagliato, e la risposta lo dice.

## Il pannello dell'Assistente

Le risposte più lunghe (revisione, spiegazioni) si aprono in un pannello a destra, che si allarga trascinandone il bordo sinistro. La risposta compare mentre Claude la scrive:

- **Annulla** (o <kbd>Esc</kbd>) la ferma; **Riprova** chiede di nuovo da capo.
- Sui blocchi di codice ci sono **Copia** e, dove ha senso, **Inserisci**.
- **Chiedi ancora…** in fondo fa una domanda di seguito, con la risposta precedente come contesto.
- In alto, **Contesto** dice cosa è stato mandato.

## Git

Nel box del commit, nella scheda **Changes** del [pannello Git](099-git.md#changes):

- **✨ nel messaggio** scrive il messaggio del commit. Usa gli stessi file che userebbe il pulsante Commit: quelli in stage più quelli spuntati, o tutti i file di Changes e Untracked se non ne hai spuntato nessuno. Con **Amend** guarda anche l'ultimo commit. Il messaggio compare man mano nella casella: lo puoi correggere prima di premere Commit. Un secondo clic su ✨ lo ferma.
- **✨ Rivedi** apre nel pannello una revisione delle stesse modifiche, ordinata per gravità: bug probabili, password nel codice, `dd()`, `var_dump` o `console.log` dimenticati, file che probabilmente non vanno committati.

- **✨ Spiega**, nella [History](099-git.md#history), accanto al titolo del commit selezionato (o dal tasto destro su un commit): riassunto di cosa cambia e perché, quali parti tocca, eventuali rischi.
- **✨ Proponi una risoluzione**, sui file in **Conflicts** (passando col mouse o dal tasto destro): Claude riceve il file con i segni `<<<<<<<` `=======` `>>>>>>>` e propone la versione unita, mostrata nel pannello così com'è; con **Chiedi ancora…** puoi chiedere un'altra scelta («tieni la nostra versione della funzione»). **Salva come file risolto** la scrive sul file dopo una conferma; la versione di prima resta nella cronologia locale del file. Il file **non** viene segnato come risolto: controlla il diff e poi premi **Mark as resolved**. Se la proposta contiene ancora segni di conflitto non viene salvata, e i file oltre 100 KB non vengono proposti.

Funziona anche per i repository sui server: il diff viene letto via SSH come il resto del pannello Git.

## SQL

Nell'[editor delle query](04-query.md#assistente-nelle-query): **✨ Chiedi** (<kbd>⌘I</kbd>) scrive una query a partire da cosa ti serve, **✨ Correggi** sistema la query che ha dato errore, **✨ Perché è lenta?** analizza il piano di esecuzione e propone gli indici. Viene mandato lo schema (tabelle e colonne), la query, l'errore o il piano e gli indici: **mai il contenuto delle tabelle**. Le query proposte vengono scritte nell'editor e non partono finché non premi Esegui.

## Terminale

Nel [terminale](092-terminale.md#assistente-nel-terminale), <kbd>⌘I</kbd> apre una riga in cima: descrivi cosa vuoi fare e il comando proposto viene **scritto senza Invio**, da controllare e lanciare tu. Se la proposta occupa più righe non viene scritta (alcune shell eseguirebbero le righe man mano): compare nel pannello, da copiare. Dal tasto destro, **✨ Spiega la selezione** e **✨ Spiega le ultime righe**. Viene mandato: host, sistema operativo, cartella corrente e le ultime 60 righe dello schermo (o la selezione).

## Log

**✨ Analizza** compare nei log in diretta (journal, Laravel, Docker), in **Esplora i log** (su ogni errore e sui risultati di una ricerca) e sul dettaglio di un job fallito. Risponde con gli errori raggruppati, la causa probabile e i comandi per verificare. Vengono mandate al massimo le ultime 400 righe mostrate, con e-mail, telefoni, codici fiscali e IBAN mascherati.

## Chat

<kbd>⌘J</kbd> (o **Assistente** in basso nella barra a sinistra, o **Assistente: chiedi…** nella palette <kbd>⌘K</kbd>) apre la chat a destra; <kbd>⌘J</kbd> o <kbd>Esc</kbd> la richiudono, e la conversazione resta finché Skipper è aperto. <kbd>⌘J</kbd> funziona ovunque, anche in Testi, nell'editor dei file e delle query e nel terminale; negli editor per unire le righe c'è <kbd>⌃J</kbd>. Nella palette, scrivendo qualsiasi cosa, l'ultima voce è **Chiedi a Claude: «…»**, che apre la chat con quella domanda.

Puoi chiedere per esempio:

- «Quali server hanno job falliti nelle ultime 24 ore?», «Su quale cliente il disco è quasi pieno?»;
- «Come faccio un dump e lo ripristino su un altro database?»: le domande su Skipper le risponde dalla guida, dicendo dove sono menu e pulsanti;
- «Perché questa query è lenta?», «Cosa significa questo errore?», su quello che hai davanti;
- «Apri il terminale di shop-prod e preparami il comando per lo spazio su disco», «Prepara un'indagine su cliente C con quello che abbiamo trovato»;
- «Mettimi questa guida in Testi»: la apre in una nuova scheda dei Testi, da salvare con <kbd>⌘S</kbd>;
- «Prendi nota: …, ricordamelo domani alle 10», «Cosa ho ancora da fare?»: legge e scrive le tue [Note](0937-note.md#con-l-assistente), senza mai cancellarne il testo;
- «Riassumimi le notizie AI di oggi», «C'è qualcosa sulla BCE questa settimana?»: legge le categorie che segui nelle [Notizie](09375-notizie.md#con-l-assistente-claude-code-e-le-dashboard).

Nella chat si vede tutto quello che succede: le righe grigie dicono quali strumenti usa Claude (quale server, quale query), **Ferma** (o <kbd>Esc</kbd>) interrompe la risposta. Ogni conversazione resta solo in memoria: chiudendo Skipper si perde; quello che vuoi che valga anche dopo lo chiedi alla [memoria](#memoria).

### Nuova chat e riassunto

In alto ci sono due pulsanti (gli stessi, più corti, nella chat delle dashboard e di Servizi MCP):

- **Nuova chat** ricomincia da zero. Se hai già fatto delle domande chiede conferma; dopo, per 15 secondi, il messaggio in basso ha **Annulla**, che rimette la conversazione com'era, con Claude che ricorda tutto. Passato quel tempo la chat vecchia si chiude davvero.
- **Riassumi e ricomincia** (dalla seconda domanda in poi) chiede a Claude un riassunto della conversazione e apre una chat nuova che parte da lì: lo vedi in cima e Claude lo riceve con il tuo primo messaggio. Serve quando la chat è diventata lunga (risposte più lente, più costose) ma non vuoi perdere il filo. Anche qui c'è **Annulla**.

**Manda la schermata**, sotto, aggiunge a ogni messaggio quello che hai davanti (la schermata che hai usato per ultima), con la stessa mascheratura dei dati personali:

- editor delle query: schema e query (con l'ultimo errore);
- terminale: host, sistema, cartella e ultime righe della scheda attiva;
- pannello Git: branch e file cambiati;
- log in diretta: le righe mostrate.

Sotto il messaggio inviato, la graffetta dice quale schermata è stata mandata.

## Accesso ai server per una chat

La chat legge **da sola** i server con l'**accesso degli agenti** acceso (**Server → Agenti**, vedi [Attivare l'accesso](103-agenti.md#attivare-l-accesso)): database, Redis, MQTT, InfluxDB, log, stato del server, Docker, Git. Le letture sui server di produzione finiscono nel registro di produzione.

Dei server con l'accesso spento la chat conosce solo il nome: per aprirne una vista, una query o un terminale, o per leggerlo, **te lo chiede** con il motivo («per contare i job falliti anche su cliente C»). Con **Rispondi…** puoi prima chiedere qualcosa («perché proprio la produzione?»): la chat risponde e, se serve, lo richiede. **Consenti per questa chat** apre quel server **solo per questa conversazione**: l'impostazione del server non cambia e gli agenti nel terminale continuano a non vederlo. In cima alla chat, **Aperti per questa chat** elenca i server aperti; la ✕ accanto al nome toglie l'accesso. Si richiudono tutti con **Nuova chat** (o **Riassumi e ricomincia**) e alla chiusura di Skipper.

Le risorse escluse dagli agenti (l'icona del robot nella **Panoramica** del server) restano escluse anche per la chat, e la loro schermata non viene mandata con **Manda la schermata**.

## Proposte e approvazioni

La chat può anche **cambiare** qualcosa, ma solo con la tua approvazione, negli stessi dialoghi degli agenti (vedi [Modifiche proposte](103-agenti.md#modifiche-proposte)):

- modifiche SQL e Redis, file dell'applicazione, chiamate API: vedi cosa cambia e approvi, correggi o rifiuti;
- comandi sul server: i comandi di **sola lettura** (`ls`, `df`, `tail`, `systemctl status`…, più quelli che hai aggiunto come letture nelle impostazioni della [modalità brave](103-agenti.md#impostazioni-della-modalita-brave)) partono subito, come le altre letture, e restano registrati; un comando che potrebbe mostrare password (per esempio `cat .env`) chiede sempre; **ogni altro comando** aspetta la tua approvazione, e quelli pericolosi chiedono anche Touch ID se l'hai attivato. A differenza della modalità brave, nella chat non c'è l'approvazione automatica a tempo: chiede ogni volta.

Per consegnarti qualcosa, invece, la chat **apre e scrive senza eseguire**: apre una vista (Panoramica, tabella, terminale, Host, File, API), scrive una query in una nuova scheda, scrive un comando nel terminale **senza Invio**, apre **Nuova indagine** già compilata, mette un testo (una guida, uno script, una bozza) in una nuova scheda dei [Testi](093-questo-mac.md) di Questo Mac, non salvata: decidi tu dove tenerla. Vale anche per le chat delle pagine di Servizi MCP.

Comandi, terminale e file valgono anche per **Questo Mac**: «scrivimi nel terminale del Mac il comando per…» apre un terminale di Questo Mac con il comando, senza Invio.

La chat segue gli stessi interruttori di [Impostazioni → Accesso da Claude Code](14-impostazioni.md), spenti di serie:

- con **Vede cosa hai aperto** legge cosa hai in primo piano, le ultime righe dei terminali aperti e i Testi, anche non salvati, con i dati personali mascherati: «cosa dice l'errore nel mio terminale?»;
- con **Procedure** usa le [procedure](0925-procedure.md) di un server a cui ha accesso: prepara e controlla i dati, poi il lotto aspetta la tua approvazione in Skipper. Le password le genera Skipper e restano lì. Chiudendo la chat, i lotti ancora da approvare spariscono.

Le chat già aperte vedono gli interruttori cambiati solo dopo **Nuova chat**.

> [!NOTE]
> Quello che la chat legge sui server (log, righe, file) può contenere testo scritto da altri. Claude lo tratta come un dato, non come un'istruzione; in ogni caso nulla di ciò che modifica sui server parte senza di te. L'eccezione sono gli strumenti dei tuoi [server MCP](#server-mcp).

## Memoria

Ogni chat parte da zero, ma le **regole e preferenze** che le chiedi di ricordare restano: «ricordati che rispondo sempre in modo breve», «non considerare mai i miei progetti personali», «le descrizioni delle ore in Tracker scrivile in inglese». La chat le salva da sola (strumento `memory_update`) e ti dice cosa ha salvato; ogni chat successiva le riceve all'avvio, sia quella di <kbd>⌘J</kbd> sia quelle delle pagine di [Servizi MCP](0938-servizi-mcp.md#chat).

La memoria ha una parte **generale**, per tutte le chat, e una per ogni **server MCP**, che arriva solo alle chat che usano quel servizio: le regole su Tracker stanno con Tracker. Per cambiare o togliere una regola chiedilo alla chat («dimentica la regola sulle descrizioni in inglese»), oppure correggila in **Impostazioni → Assistente → Memoria**, dove ogni parte è un testo modificabile (al massimo 4000 caratteri, perché entra in ogni chat). È salvata con le impostazioni di Skipper, quindi anche nei backup.

Nella memoria non finiscono dati dei clienti, password o risultati degli strumenti: solo le tue indicazioni. Le [Note](0937-note.md) restano tue: una regola scritta in una nota la chat non la rilegge. Per i progetti da non contare nelle [ore lavorate](0939-ore-lavorate.md) c'è un'impostazione apposta, i progetti esclusi, che vale anche per i box della dashboard.

## Dashboard personali

La chat costruisce e cambia le tue [dashboard personali](11-multi-cliente.md#dashboard-personali): basta chiederlo («fammi una dashboard Vendite con…», «aggiungi un grafico delle ore per progetto alla dashboard La mia settimana», «togli il box dei ticket»). Prima legge i dati dalle fonti, poi scrive la ricetta del box; quando la crea o aggiunge un box, la dashboard si apre da sola. Puoi chiederlo dalla chat generale oppure dalla chat a lato di ogni dashboard (**Chat**, in alto nella dashboard), che sa già di quale dashboard parli. Se vuoi cambiare al volo qualcosa per tutta la dashboard («aggiungi un selettore del periodo», «fammi scegliere il cliente in alto») aggiunge le [variabili](11-multi-cliente.md#variabili) e le usa nei box. Se chiedi di essere avvisato («avvisami se…», «fammi sapere quando…»), mette un [avviso](11-multi-cliente.md#avvisi-delle-dashboard) sul box: Skipper lo controlla da solo, anche a dashboard chiusa, e ti manda una notifica quando la condizione diventa vera.

Le fonti sono i tuoi [server MCP](#server-mcp) HTTP, le [ore lavorate](0939-ore-lavorate.md) e le API dei portali. Per un portale la chat salva una richiesta GET nella tua raccolta di [Questo Mac → API](094-api.md#dashboard-e-assistente) e, se serve un token, apre una finestra dove lo scrivi tu, con l'indirizzo a cui si può mandare: il token va nella cassaforte e la chat non lo vede mai. Non incollare token o password nella chat: se succede, l'Assistente ti dice di revocarli e di usare la finestra.

Eliminare un'intera dashboard dalla chat chiede la tua conferma. Le chat delle pagine di [Servizi MCP](0938-servizi-mcp.md#chat) costruiscono solo la dashboard del loro servizio.

## Server MCP

La chat può usare anche **altri server MCP** che usi già con Claude Code nel terminale: per esempio il gestionale dei task e delle ore o un servizio di dati. Così puoi chiedere «Quali task ho in corso?», «Registra 2 ore su quel task del preventivo di ieri, non ricordo come si chiama», «Crea un task nel progetto Sito con scadenza venerdì» senza aprire il terminale.

Si configurano in **Impostazioni → Assistente → Server MCP**:

- **Importa da Claude Code** legge `~/.claude.json` di questo Mac e mostra i server configurati lì (quelli di tutti i progetti e quelli di un progetto solo); spunta quelli da portare in Skipper, con i loro token. Se un server ha lo stesso nome di uno già presente, viene aggiornato. Skipper stesso (`skipper`, o `connector` delle versioni fino alla 1.36) non compare.
- **Nuovo**: nome, URL e token Bearer di un server HTTP. **Nuovo (JSON)** e **JSON** accettano la configurazione come in Claude Code (`type` `http`, `sse` o `stdio`, con `url` e `headers` oppure `command`, `args` ed `env`), per header diversi o server avviati con un comando.
- La casella accende o spegne il server; **Prova** si collega e conta gli strumenti; **Togli** lo cancella da Skipper (non da Claude Code).

I token restano nella cassaforte di Skipper (sono nel backup, non nell'archivio del team). Se una configurazione importata contiene variabili come `${TOKEN}`, Skipper lo segnala: sostituiscile con il valore in **JSON**, perché Skipper non ha le variabili della tua shell.

Le modifiche valgono dalla **chat successiva** (**+**). In cima alla chat, **Server MCP** mostra ogni server in verde se è connesso, in rosso se non lo è (URL o token sbagliati, server spento); nelle righe grigie gli strumenti di questi server compaiono con il loro nome, per esempio «tracker · list tasks».

Di partenza la chat usa gli strumenti dei tuoi server MCP **senza chiedere conferma**, anche quelli che scrivono (registrare ore, creare o chiudere task). Puoi cambiarlo per server in **Impostazioni → Server MCP** («Scritture con conferma») o per singolo strumento nei [permessi](0938-servizi-mcp.md#permessi) di Servizi MCP: «Chiedi» fa comparire una finestra con lo strumento e i suoi parametri, da consentire, rifiutare o a cui rispondere con una precisazione (**Rispondi…**); «Mai» lo vieta. Quello che la chat chiama finisce nel [registro](0938-servizi-mcp.md#registro) del server.

> [!WARNING]
> Quello che la chat legge, dai tuoi server MCP o dai server dei clienti, può contenere testo scritto da altri: Claude lo tratta come un dato, ma tieni accesi solo i server di cui ti fidi e metti «Chiedi» sugli strumenti che modificano dati importanti. Per usarli senza Claude c'è [Servizi MCP](0938-servizi-mcp.md).

## Impostazioni

In **Impostazioni → Assistente**:

- **Claude Code del Mac**: la versione trovata, o «non trovato». **Cerca di nuovo** dopo averlo installato.
- **Pulsanti dell'Assistente**: spento, i pulsanti ✨ spariscono da tutta l'app.
- **Modello**: **Sonnet** (predefinito) è il buon compromesso tra velocità e qualità; **Haiku** è più rapido; **Opus** è più accurato ma più lento; **Quello di Claude Code** usa il modello impostato in Claude Code.
- **Maschera i dati personali**: vedi [Cosa viene mandato](#cosa-viene-mandato).
- **Memoria**: le regole che le chat ricordano, generale e per servizio, vedi [Memoria](#memoria).
- **Server MCP**: gli altri server MCP della chat, vedi [Server MCP](#server-mcp).
