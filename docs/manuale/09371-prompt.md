# Prompt

**Prompt** serve a scrivere i prompt per Claude Code, o per un altro agente, senza dimenticare niente. Butti giù le idee come vengono, anche a punti: Skipper ti dice cosa manca, Claude ti fa le domande giuste, riordina il testo e lo rilegge. Alla fine il prompt va in un Claude Code di questo Mac oppure negli appunti.

Si apre dalla barra laterale (**Prompt**, sotto Note) o da <kbd>⌘K</kbd> (**Prompt**, **Nuovo prompt…**). Come gli altri strumenti si può [fissare](01-introduzione.md#fissati) e **affiancare**, per esempio accanto al terminale.

Qui ci sono i **prompt liberi**, non legati a nessun progetto. I prompt di un progetto di [Multitasking](09376-multitasking.md#prompt) si scrivono nella linguetta del progetto, dove hanno anche i file del repository con `@`, lo stato git e il `CLAUDE.md`. Con Multitasking acceso, sotto i prompt liberi c'è l'elenco **Nei progetti**: il clic li apre nella loro linguetta. Quando la pagina è stretta, per esempio in una metà della vista affiancata, l'elenco diventa un menu sopra il testo e la colonna con Intervista, controlli e suggerimenti va sotto il testo (il bordo si trascina).

A sinistra ci sono i prompt, dal più recente, e **Nuovo prompt**. Al centro il testo, in Markdown, con il titolo sopra (se lo lasci vuoto vale la prima riga). Ogni modifica si salva da sola, come nelle [Note](0937-note.md). A destra c'è la colonna dei suggerimenti. Elenco e colonna si allargano trascinandone il bordo.

## Modelli

La freccia accanto a **Nuovo prompt** fa partire il prompt da un modello, con le sezioni che servono e i punti da completare tra `<…>`: il cursore è già sul primo.

- **Già pronti**: **Bug** (atteso e osservato, come riprodurre, dove, verifica), **Nuova funzione**, **Modifica o refactoring**, **Indagine**.
- **I tuoi**: **… → Salva come modello…** salva il prompt aperto con un nome; un modello con lo stesso nome viene sostituito. **… → Elimina un modello** lo toglie. I tuoi modelli valgono per tutti i progetti e finiscono nel backup delle impostazioni.

## Controlli

Mentre scrivi, senza Claude e senza attese, **Controlli** dice cosa manca:

- **Come si verifica**: nessun test, comando o controllo per capire che il lavoro è fatto;
- **File o punti del codice**: nessun file, percorso o codice citato;
- **Obiettivo in apertura**: un prompt lungo che non dice subito cosa vuoi;
- **Parole vaghe**: «migliora», «come prima», «ecc.», «sistema» all'inizio di un punto…

Due casi sono sottolineati direttamente nel testo: un punto che comincia con «questo» o «quello», che letto da solo non si capisce a cosa si riferisca, e un divieto come «non usare X» senza dire cosa usare invece.

I primi tre compaiono solo quando il prompt supera una quindicina di parole. L'ingranaggio accanto a **Controlli** spegne quelli che non ti servono.

## Suggerimenti di Claude

Quando smetti di scrivere per un paio di secondi, Claude (sempre **Haiku**, il modello più veloce) rilegge il prompt (in un progetto, con il suo contesto) e propone al massimo quattro **suggerimenti**: domande, informazioni che mancano, rischi, richieste in contraddizione tra loro o, in un progetto, con il suo `CLAUDE.md`.

- **Aggiungi** mette in fondo al prompt la riga proposta. Le parti tra `<…>` sono da completare: le sai solo tu.
- La ✕ lo scarta, e Claude non lo propone più per quel prompt.

Claude non viene richiamato per una correzione di poche lettere, ma solo quando il testo è cambiato davvero. La freccia circolare chiede subito, la casella **attivi** spegne i suggerimenti. Servono l'[Assistente](104-assistente.md) acceso e il consenso: la prima volta la colonna lo chiede con un pulsante, invece di interromperti mentre scrivi.

## Intervista

**Intervista** è il modo più rapido per non lasciare fuori niente. Claude legge il prompt e ti fa da 3 a 5 domande sulle lacune: il risultato atteso, come si verifica, cosa resta fuori, i casi limite, i dati che servono.

Le domande arrivano una alla volta. Rispondi scegliendo una delle opzioni proposte o scrivendo (<kbd>⌘</kbd> <kbd>↩</kbd> per aggiungere la risposta), oppure premi **Salta**. Ogni risposta finisce in fondo al prompt, sotto il titolo **Chiarimenti**: il testo che hai scritto non viene mai riscritto. Finite le domande, **Altre domande** chiede di nuovo sul prompt aggiornato, senza ripetere quelle già fatte.

L'Intervista usa il modello scelto in **Impostazioni → Assistente**.

## Sistema

**Sistema** trasforma la bozza, il flusso di idee o l'elenco di punti, in un prompt ordinato. In apertura l'obiettivo, poi solo le sezioni che servono: Contesto, Requisiti, Vincoli, Fuori ambito, Verifica, Domande aperte. Claude tiene le tue parole e i riferimenti a file e funzioni, non inventa requisiti, e quello che manca lo mette in **Domande aperte** invece di indovinarlo.

La proposta compare mentre Claude la scrive; poi l'editor mostra le differenze dal tuo testo: in rosso quello che toglie, in verde quello che aggiunge. **↶ Tieni il mio** su un blocco lo rimette com'era, e puoi anche correggere la proposta a mano. **Applica** la fa diventare il prompt, **Annulla** lascia il prompt com'era. Il testo di prima resta comunque nelle Versioni.

Durante la revisione i suggerimenti, l'Intervista e l'invio aspettano.

## Analizza

**Analizza** chiede a Claude una revisione del prompt: al massimo otto problemi (ambiguità, informazioni che mancano, rischi, richieste in contraddizione), dal più grave, con il colore della gravità.

- Un clic su un problema seleziona nel testo il punto a cui si riferisce.
- **Aggiungi**, quando Claude propone una riga, la mette in fondo al prompt; le parti tra `<…>` sono da completare.
- La ✕ scarta il problema; quella in alto chiude l'analisi.

Sistema e Analizza usano il modello scelto in **Impostazioni → Assistente**.

## Inviare il prompt

**Invia a Claude Code** incolla il prompt in un Claude Code aperto nel [Terminale di Questo Mac](093-questo-mac.md), scegliendolo accanto al pulsante per cartella, titolo e stato. Poi ti porta alla sua linguetta. **Invio non viene premuto**: rileggi il prompt in Claude Code e lo mandi tu.

Skipper vede i Claude Code di questo Mac con il plugin di [Accesso da Claude Code](103-agenti.md#sessioni-di-claude-code): senza plugin l'elenco resta vuoto. Quelli aperti in iTerm, in VS Code o in un altro programma non si possono raggiungere: lì incolli tu, dopo **Copia**.

Subito prima di incollare, Skipper controlla che nel terminale ci sia davvero Claude Code in primo piano. Se c'è una shell o un altro programma, non incolla e mette il prompt negli appunti. Non incolla nemmeno:

- se Claude Code aspetta un permesso: rispondi prima nel terminale;
- se la sessione tmux è in modalità scorrimento: esci con <kbd>q</kbd>;
- se il campo di Claude Code è in modalità shell (`!`): esci con <kbd>⌫</kbd> nel campo vuoto;
- se il terminale non ha attivo l'incolla protetto, che tiene insieme le righe: anche in questo caso il prompt va negli appunti.

Se nessun Claude Code è raggiungibile, **Apri Claude Code…** chiede una cartella e lo apre lì, nel Terminale di Questo Mac. Quando compare nell'elenco, premi **Invia**. Skipper non incolla da solo in un terminale appena aperto: finché Claude Code non è partito, il prompt finirebbe nella shell.

**Copia** mette il prompt negli appunti.

## Agganciare un prompt a un progetto

Quando capisci a quale progetto appartiene, **… → Aggancia a un progetto** sposta il prompt nella linguetta di quel progetto in Multitasking. Lì si scrive con anche `@`, lo stato git e il `CLAUDE.md`, e si invia nella sessione tmux del progetto. Il messaggio che conferma lo spostamento ha **Apri**, per andarci subito.

Dalla linguetta del progetto, **… → Rendi libero** lo riporta qui, e **Sposta in un altro progetto** lo cambia di progetto. Un prompt di un progetto eliminato resta in **Nei progetti** con «progetto non trovato»: il clic propone di renderlo libero.

## Cosa viene mandato a Claude

Per un prompt libero, a suggerimenti, Intervista, Sistema e Analizza va solo il testo del prompt. Valgono la [mascheratura dei dati personali](104-assistente.md#cosa-viene-mandato) e le altre regole dell'Assistente, tranne che per **Sistema**: manda il testo senza mascherarlo, perché la proposta prende il posto del prompt e i segnaposto della mascheratura ci finirebbero dentro. I modelli non usano Claude.

## I prompt in Note

I prompt sono note di tipo **Prompt**: li trovi in [Note](0937-note.md#tipi-di-nota) sotto il filtro **Prompt**, nella ricerca di ⌘K e nelle Versioni. Si scrivono però solo qui o nel loro progetto: aprirne uno da Note o da ⌘K porta al posto giusto. Così lo stesso testo non è mai aperto in due editor che salvano da soli.
