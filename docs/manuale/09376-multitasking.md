# Multitasking

**Multitasking** serve a lavorare su più progetti in parallelo senza perdere il filo. Raccoglie in una pagina i progetti che sviluppi: quelli dei clienti e le librerie, come il core di Sinlog. Ogni progetto ha una scheda con la sua cartella sul server dove sviluppi, le sessioni tmux e i Claude Code aperti, e i suoi server. Tutto sta in una griglia sola, così nessuna sessione resta accesa senza che te ne accorga. Il progetto su cui lavori si apre in una linguetta sua, con il suo terminale, dove parte subito Claude Code, e i suoi file.

È una pagina **personale**, spenta finché non la accendi. Gli altri utenti di Skipper non la vedono e il loro menu non cambia. L'elenco dei progetti resta su questo Mac e non va al team.

## Impostazioni

In **Impostazioni → Multitasking**:

- **Pagina Multitasking**: accesa, **Multitasking** compare in fondo agli strumenti in cima alla barra laterale (lo puoi trascinare dove vuoi) e in ⌘K.
- **Server di sviluppo**: il server dove sviluppi i progetti. Deve essere un server SSH salvato in Skipper. Si sceglie una volta sola, qui: finché manca, la pagina lo ricorda con un pulsante che porta a queste impostazioni.
- **Apri Claude Code con il progetto**: accesa di serie. Vedi [Claude Code parte con il progetto](#claude-code-parte-con-il-progetto).

## I progetti

**Nuovo** apre il modulo:

- **Nome**: come compare sulla scheda. Dà anche il nome alla sessione tmux del progetto, `progetto-<nome>` (per esempio `progetto-acme`).
- **Tipo**: **Cliente**, **Libreria** (anche il core di Sinlog) o **Interno**. Compare come etichetta sulla scheda e serve a filtrare. Un secondo clic lo toglie.
- **Cartella del progetto sul server di sviluppo**, per esempio `~/projects/sinlog-v4/sinlog-acme`. Il campo suggerisce i repository git che Skipper trova in `~/projects` del server di sviluppo. Sotto, in **Forse:**, compaiono quelli con il nome del progetto.
- **Server del progetto**: sotto **Suggeriti** ci sono i server con il nome del progetto o nel suo workspace. Gli altri si cercano per nome o workspace.
- **Note**: cosa c'è in corso, branch, referenti. Le prime righe compaiono sulla scheda.

La matita riapre il modulo, dove c'è anche **Elimina**: è nella colonna a sinistra della linguetta del progetto, accanto alla **stella** che lo segna in corso. Eliminare un progetto lo toglie solo dall'elenco: cartella, sessioni e server restano come sono.

## Le schede

Ogni scheda mostra:

- il nome, il tipo e la cartella;
- accanto al nome, l'etichetta **tmux**, discreta, se il progetto ha sessioni tmux aperte sul server di sviluppo (con il numero, se sono più di una) e l'etichetta **Claude** se c'è un Claude Code aperto: verde se sta lavorando, gialla se è fermo;
- il branch e il numero dei file modificati, oppure un avviso se la cartella non esiste sul server di sviluppo;
- le sessioni tmux del progetto, una per riga con il nome: se sono agganciate (un terminale le sta mostrando) o staccate, quando sono state usate l'ultima volta e i Claude Code che ci girano, oppure **senza Claude Code**;
- i Claude Code che lavorano nella cartella del progetto fuori dalle sue sessioni, cioè fuori da tmux, in una sessione condivisa con altri progetti, oppure come **sessione in background** di Claude Code, con il suo nome (vedi [Le sessioni in background di Claude Code](#le-sessioni-in-background-di-claude-code));
- le note e i server del progetto.

Il bordo è verde quando Claude Code sta lavorando e azzurro quando ci sono sessioni aperte. Lo stato di Claude Code è:

- **al lavoro**: sta usando il processore, oppure ha scritto nella conversazione negli ultimi 45 secondi. Quando finisce, la scheda passa a **fermo** entro un minuto circa. Così resta **al lavoro** anche durante un comando di parecchi minuti, quando nella conversazione non scrive niente;
- **fermo da …**: ha finito, oppure aspetta una tua risposta.

In cima vengono i progetti con Claude Code al lavoro, poi quelli con sessioni aperte, poi quelli segnati con la **stella** (in corso), poi gli altri, in ordine di nome. La stella si mette e si toglie nella linguetta del progetto; sulla scheda si vede soltanto.

La scheda non ha pulsanti: mostra cosa c'è di aperto e di configurato, e il **clic sulla scheda** apre il progetto. Un progetto aperto in una linguetta ha il bordo verde e l'etichetta **APERTO** con il pallino che pulsa: il clic ti riporta alla sua linguetta.

In alto puoi cercare un progetto per nome o cartella, filtrare per tipo e tenere **Solo con sessioni aperte**.

In fondo alla griglia, **Altre sessioni sul server di sviluppo** elenca le sessioni che non sono di nessun progetto e i Claude Code fuori da tmux e fuori dalle cartelle dei progetti. Il clic le apre nella linguetta **Altre sessioni**.

## Una scheda per ogni progetto aperto

Il clic sulla scheda apre il progetto in una **linguetta sua** dentro la pagina, accanto a **Progetti**. Ogni progetto su cui lavori ha la sua linguetta e dentro c'è solo quello che è suo, così i progetti non si mescolano:

- a sinistra, una colonna con nome, tipo, cartella, branch e file modificati, le sessioni tmux e i Claude Code del progetto, i suoi server e le note per intero. La colonna si allarga trascinandone il bordo;
- a destra, **Terminale tmux** e **File** del server di sviluppo, i **[Prompt](#prompt)** per Claude Code e un pulsante per ogni **server del progetto**.

**Terminale tmux** è sempre una sessione tmux, mai una shell semplice: la sessione `progetto-<nome>`, nella cartella del progetto. Se non c'è Skipper la crea. Se il progetto ha già una sessione aperta, Skipper mostra quella e non ne crea una seconda. La sessione sopravvive alla chiusura della linguetta e di Skipper, per questo la scheda del progetto la segnala con l'etichetta **tmux**. Il terminale ha le sue schede, una per sessione, come il Terminale del server di sviluppo.

### Claude Code parte con il progetto

Quando apri un progetto, Skipper scrive `claude` nel suo terminale e Claude Code parte nella cartella del progetto, senza che tu debba avviarlo. Lo fa quando la sessione tmux è nuova, oppure quando esiste già ma è ferma al prompt della shell e dentro non c'è Claude Code.

Non scrive niente se nella sessione Claude Code c'è già, o se sta girando altro (un editor, un comando): in quel caso trovi la sessione com'era. Non lo fa nemmeno con **Mostra** su una sessione, né tornando a una linguetta già aperta.

Si spegne in **Impostazioni → Multitasking → Apri Claude Code con il progetto**.

**File** apre la cartella del progetto nei file del server di sviluppo.

Nella colonna, **Mostra** accanto a una sessione la porta nel terminale della linguetta. La sessione che è già nel terminale è evidenziata con la scritta **nel terminale qui accanto** al posto del pulsante. Anche il clic sul nome della sessione la porta in primo piano.

### I server del progetto

Il clic su un server, nella colonna o tra i pulsanti in alto, lo apre **dentro la linguetta**, con tutta la sua pagina: Panoramica, database e altre risorse, File, Terminale, Host, Laravel, Log, Docker, Timeline, API e Tunnel. Funziona come la pagina del server che apri dalla barra laterale, e un server di produzione resta segnato **PROD** e con il bordo rosso. 

Finché la linguetta del progetto è in primo piano, quello che riguarda i suoi server resta lì: **Mostra nei File**, **Apri terminale qui**, una tabella o una query aperte da un'altra sezione compaiono nel server dentro la linguetta, senza portarti alla sua pagina. Lo stesso vale per i file e il terminale del server di sviluppo.

Escono dalla pagina solo i moduli di modifica: la matita **Server**, la modifica di una risorsa e **Nuova risorsa** aprono il modulo dell'app.

Se lo stesso server è aperto anche dalla barra laterale, le due pagine condividono le schede salvate di terminale e database: conviene lavorarci da una parte sola.

Il pallino sulla linguetta dice lo stato del progetto: verde che pulsa se Claude Code sta lavorando, giallo se è fermo, azzurro se c'è solo tmux.

La ✕ sulla linguetta chiude il terminale, i file e le pagine dei server del progetto. Le risorse già connesse (un database, Redis) restano connesse: si disconnettono dalla loro ✕ o dalla barra laterale. Se il progetto ha sessioni tmux aperte, Skipper chiede se chiudere anche quelle: se confermi le chiude, con **Annulla** restano aperte sul server di sviluppo e le ritrovi sulla scheda del progetto.

Le sessioni che non sono di nessun progetto si aprono nella linguetta **Altre sessioni**, con l'elenco a sinistra (**Mostra** e ✕ per ognuna) e il terminale a destra. La ✕ della linguetta non chiude le sessioni.

Il terminale delle linguette è separato dal Terminale del server di sviluppo: le schede che hai salvato lì non cambiano.

Le linguette restano aperte, con terminali, file e server, anche se passi a un'altra pagina di Skipper e poi torni. Si perdono solo chiudendo Skipper: le sessioni tmux restano e si riaprono con un clic sulla scheda.

## Prompt

**Prompt**, accanto a **Terminale tmux** e **File** nella linguetta del progetto, serve a scrivere i prompt per il Claude Code del progetto senza dimenticare niente. Butti giù le idee come vengono, anche a punti; Skipper ti dice cosa manca, Claude ti fa le domande giuste e alla fine il prompt va nel terminale del progetto.

A sinistra ci sono i prompt del progetto, dal più recente, e **Nuovo prompt**. Al centro il testo, in Markdown, con il titolo sopra (se lo lasci vuoto vale la prima riga). Ogni modifica si salva da sola, come nelle [Note](0937-note.md). A destra c'è la colonna dei suggerimenti. Elenco e colonna si allargano trascinandone il bordo. Il pulsante **…** accanto al titolo salva il prompt come modello o lo elimina.

Scrivendo **@** compaiono i file del repository del progetto e le sue definizioni: funzioni, classi, interfacce, tipi, trait, struct ed enum in PHP, TypeScript, JavaScript, Vue, Rust, Python e Go (fuori da `vendor`, `node_modules` e `dist`). Un file si cita con il suo percorso; una definizione con il nome, il file e la riga, per esempio `` `ClientList` (src/ClientList.tsx:5) ``. Così Claude Code non deve cercarli. File e definizioni si leggono la prima volta che apri i prompt del progetto.

### Modelli

La freccia accanto a **Nuovo prompt** fa partire il prompt da un modello, con le sezioni che servono e i punti da completare tra `<…>`: il cursore è già sul primo.

- **Già pronti**: **Bug** (atteso e osservato, come riprodurre, dove, verifica), **Nuova funzione**, **Modifica o refactoring**, **Indagine**.
- **I tuoi**: **… → Salva come modello…** salva il prompt aperto con un nome; un modello con lo stesso nome viene sostituito. **… → Elimina un modello** lo toglie. I tuoi modelli valgono per tutti i progetti e finiscono nel backup delle impostazioni.

### Controlli

Mentre scrivi, senza Claude e senza attese, **Controlli** dice cosa manca:

- **Come si verifica**: nessun test, comando o controllo per capire che il lavoro è fatto;
- **File o punti del codice**: nessun file, percorso o codice citato;
- **Obiettivo in apertura**: un prompt lungo che non dice subito cosa vuoi;
- **Parole vaghe**: «migliora», «come prima», «ecc.», «sistema» all'inizio di un punto…

Due casi sono sottolineati direttamente nel testo: un punto che comincia con «questo» o «quello», che letto da solo non si capisce a cosa si riferisca, e un divieto come «non usare X» senza dire cosa usare invece.

I primi tre compaiono solo quando il prompt supera una quindicina di parole. L'ingranaggio accanto a **Controlli** spegne quelli che non ti servono.

### Suggerimenti di Claude

Quando smetti di scrivere per un paio di secondi, Claude (sempre **Haiku**, il modello più veloce) rilegge il prompt con il contesto del progetto e propone al massimo quattro **suggerimenti**: domande, informazioni che mancano, rischi, richieste in contraddizione tra loro o con il `CLAUDE.md` del progetto.

- **Aggiungi** mette in fondo al prompt la riga proposta. Le parti tra `<…>` sono da completare: le sai solo tu.
- La ✕ lo scarta, e Claude non lo propone più per quel prompt.

Claude non viene richiamato per una correzione di poche lettere, ma solo quando il testo è cambiato davvero. La freccia circolare chiede subito, la casella **attivi** spegne i suggerimenti. Servono l'[Assistente](104-assistente.md) acceso e il consenso: la prima volta la colonna lo chiede con un pulsante, invece di interromperti mentre scrivi.

### Intervista

**Intervista** è il modo più rapido per non lasciare fuori niente. Claude legge il prompt e ti fa da 3 a 5 domande sulle lacune: il risultato atteso, come si verifica, cosa resta fuori, i casi limite, i dati che servono.

Le domande arrivano una alla volta. Rispondi scegliendo una delle opzioni proposte o scrivendo (<kbd>⌘</kbd> <kbd>↩</kbd> per aggiungere la risposta), oppure premi **Salta**. Ogni risposta finisce in fondo al prompt, sotto il titolo **Chiarimenti**: il testo che hai scritto non viene mai riscritto. Finite le domande, **Altre domande** chiede di nuovo sul prompt aggiornato, senza ripetere quelle già fatte.

L'Intervista usa il modello scelto in **Impostazioni → Assistente**.

### Sistema

**Sistema** trasforma la bozza, il flusso di idee o l'elenco di punti, in un prompt ordinato. In apertura l'obiettivo, poi solo le sezioni che servono: Contesto, Requisiti, Vincoli, Fuori ambito, Verifica, Domande aperte. Claude tiene le tue parole e i riferimenti con `@`, non inventa requisiti, e quello che manca lo mette in **Domande aperte** invece di indovinarlo.

La proposta compare mentre Claude la scrive; poi l'editor mostra le differenze dal tuo testo: in rosso quello che toglie, in verde quello che aggiunge. **↶ Tieni il mio** su un blocco lo rimette com'era, e puoi anche correggere la proposta a mano. **Applica** la fa diventare il prompt, **Annulla** lascia il prompt com'era. Il testo di prima resta comunque nelle Versioni.

Durante la revisione i suggerimenti, l'Intervista e l'invio aspettano.

### Analizza

**Analizza** chiede a Claude una revisione del prompt: al massimo otto problemi (ambiguità, informazioni che mancano, rischi, richieste in contraddizione), dal più grave, con il colore della gravità.

- Un clic su un problema seleziona nel testo il punto a cui si riferisce.
- **Aggiungi**, quando Claude propone una riga, la mette in fondo al prompt; le parti tra `<…>` sono da completare.
- La ✕ scarta il problema; quella in alto chiude l'analisi.

Sistema e Analizza usano il modello scelto in **Impostazioni → Assistente**.

### Regole ripetute

Se scrivi la stessa indicazione in tre o più prompt dello stesso progetto, per esempio «compila sempre con il limite di memoria», compare la sezione **Regole ripetute**: quella regola sta meglio nel `CLAUDE.md` del progetto, che Claude Code legge sempre. Contano le righe di almeno quattro parole, fuori da titoli e blocchi di codice, senza badare a maiuscole, segni d'elenco e punto finale. Una regola che c'è già nel `CLAUDE.md` non compare.

- **Aggiungi a CLAUDE.md**, o **Tutte in CLAUDE.md**, mostra le righe e il file e, dopo la conferma, le aggiunge in fondo al `CLAUDE.md` della cartella sul server di sviluppo, sotto un titolo **## Regole** (creato se manca; il file si crea se non c'è). Skipper aggiunge soltanto: il resto del file non viene toccato. Il **commit lo fai tu**.
- **Ignora** non la propone più per quel progetto.

### Inviare il prompt

**Invia a Claude Code** incolla il prompt nella sessione tmux del progetto e ti porta al terminale. **Invio non viene premuto**: rileggi il prompt in Claude Code e lo mandi tu. Se il progetto ha più sessioni, accanto al pulsante scegli quella giusta; vengono prima quelle con Claude Code.

Subito prima di incollare, Skipper controlla che in primo piano nella sessione ci sia davvero Claude Code. Se c'è una shell o un altro programma non incolla, perché in una shell le righe del prompt potrebbero partire come comandi una per una, e mette il prompt negli appunti. Non incolla nemmeno:

- se la sessione è in modalità scorrimento: esci con <kbd>q</kbd>;
- se il campo di Claude Code è in modalità shell (`!`): con Invio il prompt partirebbe come comando. Esci con <kbd>⌫</kbd> nel campo vuoto;
- se il terminale non ha attivo l'incolla protetto, che tiene insieme le righe: anche in questo caso il prompt va negli appunti.

Un prompt che comincia con `!` o `/` viene incollato con uno spazio davanti, così Claude Code non passa in modalità shell e non lo prende per un comando come `/clear`.

**Copia** mette il prompt negli appunti. **Includi stato git** aggiunge in fondo al testo inviato o copiato il branch, i file modificati e gli ultimi commit.

### Cosa viene mandato a Claude

A suggerimenti, Intervista, Sistema e Analizza vanno il testo del prompt, il nome del progetto, branch, file modificati, ultimi commit e il `CLAUDE.md` del progetto (fino a 20 KB), letti dal server di sviluppo. Valgono la [mascheratura dei dati personali](104-assistente.md#cosa-viene-mandato) e le altre regole dell'Assistente, con un'eccezione: **Sistema** manda tutto, prompt, stato git e `CLAUDE.md`, senza mascherarlo, perché la proposta prende il posto del prompt e i segnaposto della mascheratura ci finirebbero dentro (come per la correzione di una query). Le Regole ripetute e i modelli non usano Claude.

### I prompt in Note

I prompt sono note di tipo **Prompt**: li trovi in [Note](0937-note.md#tipi-di-nota) sotto il filtro **Prompt**, nella ricerca di ⌘K e nelle Versioni. Si scrivono però solo qui: aprirne uno da Note o da ⌘K porta alla linguetta del progetto, su **Prompt**. Così lo stesso testo non è mai aperto in due editor che salvano da soli.

## Chiudere le sessioni

Nella linguetta del progetto, la ✕ accanto a una sessione la chiude, dopo la conferma. **Chiudi tutte** chiude tutte le sessioni del progetto, e lo propone anche la ✕ della linguetta del progetto. Se Claude Code sta lavorando in una di queste, l'avviso lo dice. Le modifiche ai file restano.

Una sessione appartiene a un progetto se si chiama `progetto-<nome>` (o `cliente-<nome>`, il nome di prima) oppure se tutte le sue finestre lavorano nella cartella del progetto. Una sessione con finestre di più progetti non è di nessuno, e **Chiudi tutte** non la propone mai.

Un Claude Code che non sta in nessuna sessione tmux ha la sua ✕, nella linguetta del progetto e in **Altre sessioni**. Dopo la conferma Skipper chiude il processo, come se chiudessi il terminale in cui gira. La conversazione resta e si riprende con `claude --resume`.

### Le sessioni in background di Claude Code

Claude Code può tenere una conversazione aperta **senza terminale**: succede se la avvii con `claude --bg` o se la mandi in background da Claude Code. Resta accesa sul server di sviluppo anche dopo che hai chiuso tutto, finché non la fermi. Skipper la mostra come **sessione in background** con il nome che le ha dato Claude Code, per esempio «analisi specifiche nuova funzione», nella scheda del progetto in cui lavora.

La ✕ accanto la chiude, dopo la conferma: Skipper esegue sul server di sviluppo `claude stop` con il suo identificativo. La conversazione non si perde: la ritrovi con `claude --resume`.

Da un terminale del server di sviluppo, `claude agents` le elenca e `claude attach <id>` ne riapre una. Passando il mouse sulla riga, Skipper mostra l'identificativo.

La pagina rilegge il server di sviluppo ogni 30 secondi mentre è aperta. **Aggiorna** la rilegge subito. Per leggere lo stato Skipper esegue sul server solo letture: `tmux list-panes`, `ps`, `git status`, la data delle conversazioni di Claude Code in `~/.claude/projects`, il nome delle sue sessioni in `~/.claude/sessions` e, se c'è un Claude Code aperto, il suo uso del processore, letto due volte a tre secondi di distanza: per questo la lettura dura qualche secondo.
