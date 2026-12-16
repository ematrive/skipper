# Pagine web

Le **Pagine web** tengono dentro Skipper i siti che usi tutti i giorni insieme ai server, per esempio Tasks o ntfy. Si aprono dalla barra laterale o da ⌘K, si affiancano a un server e restano collegate tra un avvio e l'altro.

## Aggiungere una pagina

Nella barra laterale, sotto gli strumenti, c'è la cartella **Pagine web**: **+ Aggiungi pagina web**, in fondo all'elenco, apre la finestra **Nuova pagina web**; la stessa voce c'è nel tasto destro sul titolo della cartella o su una pagina. Lo stesso si fa da ⌘K con **Aggiungi una pagina web…**. Chiudendo la cartella le pagine spariscono dalla barra: resta il loro numero, o in rosso quello dei messaggi da leggere.

- **Nome**: come compare nella barra laterale e in ⌘K.
- **Indirizzo**: l'indirizzo completo, con `https://` (per esempio `https://tasks.example.com/`).
- **Server** (facoltativo): il server a cui la pagina è legata. Quando affianchi qualcosa a quel server, la pagina compare per prima nell'elenco di **Affianca**.
- **Aprila all'avvio di Skipper**: la pagina si apre nascosta quando parte Skipper, così le sue notifiche arrivano anche se non l'hai ancora aperta (vedi [Notifiche](#notifiche)). Usala per i siti che avvisano, come ntfy: ogni pagina aperta occupa memoria.

Dopo il salvataggio Skipper cerca l'icona del sito e la usa al posto del mappamondo nella barra laterale, in **Affianca** e nella barra in alto della pagina. Se il sito non ne ha una, resta il mappamondo.

Col tasto destro su una pagina: **Apri**, **Apri affiancata**, **Ricarica**, **Modifica…**, **Chiudi la pagina** ed **Elimina dall'elenco…**.

## Usare una pagina

Un clic sulla pagina nella barra laterale la apre al posto del server. In alto ci sono:

- **Indietro** e **Avanti** (⌘[ e ⌘]), **Ricarica** (⌘R) e la **casetta**, che torna all'indirizzo salvato;
- l'indirizzo dove sei adesso;
- lo zoom della pagina, solo se non è al 100%: ⌘+ e ⌘− lo cambiano, ⌘0 lo rimette al 100%, e resta salvato per quella pagina;
- **Apri nel browser**, per continuare in Chrome, Firefox o Safari;
- la chiave **🔑**, per accedere con una password salvata (diventa blu quando la pagina mostra un modulo di accesso e hai una password per quel sito) e per salvarne una nuova: vedi [Password](0936-password.md#nelle-pagine-web);
- **⋯** per copiare l'indirizzo, modificare la pagina, chiuderla o eliminarla.

Anche con il cursore dentro la pagina ⌘K apre la palette, ⌘J la chat dell'Assistente, ⌘B nasconde o mostra la barra laterale e ⌘L copia l'indirizzo dove sei. Mentre scrivi in un campo del sito, però, ⌘B e ⌘K restano al sito (grassetto, link…). Funzionano anche <kbd>⌃</kbd> <kbd>Tab</kbd>, <kbd>⌘</kbd> <kbd>⌥</kbd> <kbd>←</kbd> / <kbd>→</kbd> e <kbd>⌘</kbd> <kbd>1</kbd>…<kbd>9</kbd> tra le linguette di destra, <kbd>⌘</kbd> <kbd>\</kbd> per passare all'altro lato della vista affiancata, ⌘, per le Impostazioni e F1 per la Guida.

Per incollare solo il testo, senza grassetto, colori e caratteri del sito da cui l'hai copiato (per esempio in una mail di Gmail), usa <kbd>⌥</kbd> <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>V</kbd>, cioè **Modifica → Incolla e mantieni lo stile**, come in Safari.

Un clic dentro una pagina affiancata rende attivo il suo lato (la riga blu in alto). Un file trascinato dal Finder sulla pagina arriva al sito, come in Safari: per esempio un allegato in Gmail.

Le pagine seguono il **tema** di Skipper (Chiaro, Scuro o Sistema): un sito che ha un suo tema scuro passa allo scuro insieme all'app. I siti che hanno solo il tema chiaro restano chiari.

I link che il sito apre in una nuova finestra (`target="_blank"`) si aprono nel browser predefinito. Fa eccezione la pagina di accesso del sito stesso (per esempio **Accedi** di Google, che porta ad `accounts.google.com`): si apre dentro la pagina, così l'accesso vale in Skipper e non nel browser. Anche i pulsanti come **Continua con Google**, **Accedi con Microsoft** o **Accedi con Apple** di un altro sito aprono una finestrella di Skipper: fai l'accesso lì e, finito, la finestrella si chiude da sola e la pagina è collegata. Le password salvate si scelgono dalla chiave **🔑** nella barra della pagina, che compila la finestrella (vedi [Password](0936-password.md#nelle-pagine-web)). I file scaricati (anche gli allegati di Gmail, PDF e immagini compresi) finiscono direttamente nella cartella **Download**, senza chiedere dove salvarli (se il nome è già usato diventa «nome (2).png»). Nella barra della pagina compare il nome del file, con la rotellina finché lo scaricamento è in corso: un clic lo mostra nel Finder, la ✕ lo nasconde, e dopo una ventina di secondi sparisce da solo.

Accanto al nome nella barra laterale:

- un **pallino verde** indica una pagina aperta;
- un **numero rosso** indica i messaggi da leggere, quando il sito lo scrive nel titolo, come «(3) …», oppure le notifiche arrivate da quando l'hai guardata l'ultima volta.

## Notifiche

Quando un sito manda una notifica (per esempio ntfy, all'arrivo di un messaggio), Skipper la mostra come notifica del Mac, col nome della pagina davanti al titolo, e aggiunge un numero rosso accanto alla pagina nella barra laterale. Il numero sparisce quando apri la pagina, in tutte le finestre di Skipper.

- Una pagina **affiancata** mostra il numero rosso anche sulla sua linguetta in basso a destra e, con la vista affiancata nascosta, sulla striscia sul bordo. Conta come letta solo quando il suo lato è quello attivo (la riga blu in alto): se lavori sull'altro lato, le notifiche si accumulano finché non fai clic sulla pagina.

- Il sito vede le notifiche già permesse: non serve **Concedi** o **Consenti**. La prima volta il Mac potrebbe chiedere il permesso per le notifiche di Skipper.
- Se stai già guardando la pagina e Skipper è in primo piano, la notifica del Mac non arriva, perché il messaggio è già sullo schermo.
- La pagina deve essere aperta: dopo un riavvio di Skipper le notifiche arrivano solo dalle pagine che hai riaperto o da quelle con **Aprila all'avvio di Skipper**.
- Un clic sulla notifica del Mac porta a Skipper, non direttamente alla pagina.
- Al massimo cinque notifiche ogni dieci secondi per pagina: un sito che ne manda di più non riempie lo schermo.

## Affiancare una pagina

Una pagina si mette a destra di un server, di Questo Mac o di un'altra pagina, come i server: **Affianca** nella barra in alto, poi scegli la pagina nel gruppo **Pagine web**, oppure tasto destro sulla pagina → **Apri affiancata**. Anche da una pagina web il pulsante **Affianca** mette qualcos'altro alla sua destra. Vedi [Vista affiancata](01-introduzione.md#vista-affiancata).

## Memoria e collegamento

Ogni pagina aperta resta caricata mentre lavori su altro, così ritrovi tutto com'era, ma occupa memoria (anche 100–300 MB per un sito pesante). **Chiudi la pagina** la scarica: la prossima volta che la apri riparte dall'indirizzo salvato.

Il collegamento (i cookie del sito) resta anche se chiudi la pagina o Skipper: l'accesso si fa una volta sola.

Le pagine dello stesso sito condividono l'accesso: se hai una pagina per Gmail (`mail.google.com`) e una per Google Chat (`chat.google.com`), entri in Google una volta e sei collegato in tutte e due. Siti diversi restano separati.

## Cosa non funziona come nel browser

- **Estensioni** e gestori di password esterni (1Password, Bitwarden) non ci sono. Skipper ha però il suo: propone di salvare la password quando accedi e la compila con la chiave 🔑 nella barra della pagina. Le password di Chrome si importano. Vedi [Password](0936-password.md#nelle-pagine-web).
- **Le notifiche push** che un sito manda quando non è aperto da nessuna parte non arrivano: la pagina deve essere aperta in Skipper (vedi [Notifiche](#notifiche)).
- Le pagine si presentano ai siti come il Safari del Mac (usano lo stesso motore), così Gmail, Google Chat e gli altri siti che controllano il browser le accettano. Se un sito dice comunque che il browser non è supportato, aprilo nel browser.
- **Accedi con Google** (o Microsoft) può essere rifiutato: Google a volte non permette l'accesso da un'app che non è un browser. Se succede, usa nome utente e password o apri il sito nel browser.
- Quando sopra la pagina si apre qualcosa di Skipper (un menu col tasto destro, una conferma, ⌘K), la pagina sparisce per un momento e ritorna quando lo chiudi. Il menu **⋯** della pagina invece è un menu del Mac e si apre sopra la pagina senza nasconderla. Un pannello aperto a destra (la chat dell'Assistente, le procedure di Claude Code) restringe la pagina; se non le lascia spazio la pagina si nasconde, e al suo posto un avviso dice di restringere o chiudere il pannello.
- Gli avvisi di Skipper in basso a destra restano sotto la pagina: se non li vedi, passa un attimo a un server. Per questo i file scaricati compaiono nella barra della pagina.

## Sicurezza

Le pagine sono separate dal resto di Skipper:

- un sito non può usare le funzioni di Skipper: niente accesso a server, database, password o file;
- su macOS 14 e successivi ogni sito ha i suoi cookie e i suoi dati, separati da quelli di Skipper e degli altri siti;
- quando Skipper è bloccato, le pagine sono nascoste insieme a tutto il resto.

> [!WARNING]
> Aggiungi solo siti di cui ti fidi, come faresti con le schede del browser.
