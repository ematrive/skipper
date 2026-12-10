# File sul server (SFTP e S3)

Skipper carica e scarica file come Cyberduck o Transmit, in due modi:

- **dal server (SFTP)**: **File** nella barra del server, oppure tasto destro sul server nella barra laterale → **File**, oppure ⌘K. Usa la stessa sessione SSH delle risorse, quindi non serve un secondo accesso, e non serve aprire un database. Si parte dalla cartella iniziale del server, se l'hai indicata, altrimenti da quella dell'app Laravel, altrimenti dalla home. Un server senza database (un NAS, un file server) è un server senza risorse;
- **da una risorsa S3** (AWS o compatibile: MinIO, Wasabi, Backblaze, Cloudflare R2…): vedi [S3](02-connessioni.md#s3).

Con SFTP lavori **come l'utente SSH**, con i suoi permessi: i file di altri utenti (`www-data`, `root`) spesso si leggono ma non si modificano, e l'errore lo dice chiaramente. Skipper non usa `sudo`.

## Navigare

- **Doppio clic** (o Invio) su una cartella per entrarci; **⌫** o **↑** per la cartella superiore; frecce **indietro/avanti** e **Home**.
- **Percorso**: clic su un pezzo per tornarci, clic sullo spazio libero per scrivere un percorso (`~` è la home).
- **Filtra** per nome; l'**occhio** mostra o nasconde i file nascosti (`.env`, `.git`…).
- Clic sulle intestazioni per **ordinare** (le cartelle restano in cima); le colonne si allargano trascinandone il bordo.
- Selezione multipla con **⌘ clic** e **⇧ clic**; ⌘A seleziona tutto. In fondo: quanti elementi e quanto pesano i file selezionati.
- I collegamenti simbolici mostrano dove puntano (`current → releases/42`); quelli verso una cartella si aprono come cartelle.

## Caricare

- **Trascina file o cartelle dal Finder** sull'elenco: finiscono nella cartella aperta. Rilasciali su una **cartella dell'elenco** o su un pezzo del **percorso** per caricarli lì.
- Oppure **Carica** (file) e il pulsante accanto (cartelle), o il tasto destro → **Carica file in…**.

Se qualcosa con lo stesso nome esiste già, Skipper chiede cosa fare: **mantenere entrambi** (il nuovo diventa «nome (2)»), **sostituire** (le cartelle vengono unite) o **saltare** quelli già presenti.

Un file sostituito **mantiene proprietario, gruppo e permessi** (un `.env` `640 deploy:www-data` resta così, e PHP continua a leggerlo). Quando può, Skipper scrive prima un file temporaneo e lo rinomina solo alla fine: se il trasferimento si interrompe o lo annulli, il file sul server resta quello di prima. Se invece la cartella non è scrivibile, o il gruppo del file non si può riassegnare (l'utente SSH non ne fa parte), il file viene riscritto direttamente: proprietà e permessi restano, ma un'interruzione a metà lo lascia incompleto. Su S3 i file grandi vengono caricati a pezzi da 8 MB e compaiono solo a caricamento finito.

I file di testo con fine riga Windows (`\r\n`) vengono salvati con gli stessi fine riga.

## Scaricare

**Trascina** uno o più elementi dall'elenco fuori dalla finestra, sul Finder (o sulla Scrivania): tenendo premuto compare «Preparo…», Skipper scarica i file in una cartella temporanea e appena sono pronti li puoi rilasciare dove vuoi. Se lasci il tasto prima, il trascinamento viene annullato. Per file molto grandi (oltre 2 GB) usa **Scarica**.

Oppure seleziona e premi **Scarica** (o tasto destro → **Scarica…**), poi scegli la cartella del Mac (viene ricordata). Le cartelle si scaricano con tutto il contenuto. Se nella cartella esiste già un file con lo stesso nome, il nuovo diventa «nome (2)», come nel browser.

I trasferimenti compaiono nel [riquadro in basso a destra](08-backup-e-trasferimenti.md#pannello-attivita), con avanzamento e **Annulla**; a fine download **Mostra** apre il Finder. Se alcuni file non si possono leggere (permessi), gli altri vengono trasferiti lo stesso e l'elenco degli esclusi è negli **avvisi**.

## Spostare file e cartelle

- **Trascina** uno o più elementi su una **cartella dell'elenco** o su un pezzo del **percorso** in alto (per salire di livello). L'etichetta accanto al cursore dice dove finiranno.
- Tasto destro → **Sposta in…** e scrivi la cartella di destinazione (percorso completo, o relativo a quella aperta; `~` è la home).
- **Taglia e incolla**: ⌘X (o tasto destro → **Taglia**), apri la cartella di destinazione e premi ⌘V (o tasto destro → **Incolla qui**). Se è selezionata una cartella, si incolla dentro quella. Esc annulla.

Se nella destinazione c'è già un elemento con lo stesso nome, puoi spostarlo con un nuovo nome («nome (2)») o saltarlo. Lo spostamento avviene sullo stesso server (è un cambio di nome, istantaneo anche per file grandi); su S3 è una copia seguita dall'eliminazione.

Trascinando una riga **fuori dalla finestra**, invece, i file vengono scaricati per il Finder (vedi [Scaricare](#scaricare)).

## Copiare file e cartelle

- **Copia e incolla**: ⌘C (o tasto destro → **Copia**), apri la cartella di destinazione e premi ⌘V (o tasto destro → **Incolla qui**). Le cartelle si copiano con tutto il contenuto. Quello che hai copiato resta pronto: puoi incollarlo in più cartelle. Esc annulla.
- **Duplica**: una copia accanto all'originale, con il nome «nome copia» («nome copia 2» se c'è già). Incollare nella stessa cartella da cui hai copiato fa lo stesso.

La copia avviene sul server, senza passare dal Mac: via SSH con `cp` (permessi e date restano quelli dell'originale), con un account solo SFTP leggendo e riscrivendo i file, su S3 copiando gli oggetti nello stesso bucket. Se nella destinazione c'è già un elemento con lo stesso nome, puoi copiarlo con un nuovo nome («nome (2)») o saltarlo. In basso compare l'avanzamento con **annulla**.

## Comprimere ed estrarre

Sui server SSH, tasto destro → **Comprimi**: **.zip** o **.tar.gz**, accanto all'originale («cartella.tar.gz»; con più elementi selezionati «Archivio.tar.gz»). Su un archivio (`.zip`, `.tar.gz`, `.tgz`, `.tar`, `.tar.bz2`, `.tar.xz`, `.gz`) **Estrai** lo apre accanto: se contiene un solo file o una sola cartella compare quello, altrimenti una cartella con il nome dell'archivio. Non sovrascrive mai niente: se il nome è già preso diventa «nome 2». Servono i comandi `zip`, `unzip`, `tar` e `gunzip` sul server; se ne manca uno, l'errore lo dice.

## Creare un file

Pulsante **Nuovo file** nella barra (o tasto destro → **Nuovo file…**): scrivi il nome con l'estensione (`note.md`, `.env.local`, `deploy.sh`…). Il file vuoto viene creato nella cartella aperta e si apre subito nell'editor, già nella modalità del suo tipo e con il cursore dentro: puoi scrivere senza cliccare.

## Modificare un file

Doppio clic su un file: si apre nel pannello in basso, nella modalità adatta al suo tipo. Il tipo si riconosce dal nome (`.php`, `.blade.php`, `.css`, `.scss`, `.html`, `.vue`, `.js`, `.ts`, `.json`, `.yml`, `.xml`, `.svg`, `.md`, `.py`, `.sql`, `.env`, `.ini`, `.toml`, `.sh`, `nginx.conf`, `Caddyfile`, `Dockerfile`, `.log`, `.csv`…) o, se non ha estensione, dalla prima riga (`#!/usr/bin/env bash`, `<?php`…). Il menu a destra lo cambia a mano, e la scelta viene ricordata per quell'estensione.

- **Colori** secondo il linguaggio.
- **Formatta** (⇧⌥F) riordina il codice: PHP (stile PER/PSR-12, virgolette singole come Laravel), JavaScript/TypeScript, JSON, CSS/SCSS/LESS, HTML, Vue, YAML, Markdown, **SQL** (dialetto MySQL, parole chiave in maiuscolo), **XML** e **Caddyfile** (come `caddy fmt`: blocchi rientrati con i tab, al massimo una riga vuota, nessuna riga vuota appena dentro un blocco; i testi `<<HTML … HTML` restano com'erano). Mantiene l'indentazione del file (tab o spazi), cambia solo il testo nell'editor e non salva: ⌘Z annulla.
- **Controlli mentre scrivi**: gli errori sono sottolineati in rosso, gli avvisi in giallo, e il pallino nel margine mostra il messaggio.
  - **JSON**: virgole in più, chiavi senza virgolette, commenti…
  - **YAML**: indentazione sbagliata, liste non chiuse…
  - **.env**: righe senza `=`, nomi non validi, **spazi in un valore senza virgolette** (Laravel non legge più il file), virgolette non chiuse, variabili definite due volte.
  - **JSON Lines** (`.jsonl`, `.ndjson`): ogni riga è controllata come un JSON a sé.
  - **Caddyfile**: graffe aperte e mai chiuse, o chiuse una volta di troppo.
  - **CSV**: avviso sulle righe con un numero di colonne diverso dall'intestazione, errore sulle virgolette non chiuse.
- **Verifica PHP** controlla la sintassi con il PHP del server (`php -l`, in sola lettura) e porta sulla riga dell'errore. Il controllo viene fatto anche prima di ogni salvataggio dei file `.php` sui server SSH: se c'è un errore Skipper lo dice e chiede conferma, per evitare di mettere giù il sito per un punto e virgola. Se sul server non c'è PHP lo segnala e salva normalmente.
- Anche per JSON, YAML ed `.env` con errori viene chiesta conferma prima di salvare.
- **CSV e TSV** (`.csv`, `.tsv`): il separatore (virgola, punto e virgola, tab o `|`) si riconosce dalle prime righe, ogni colonna ha il suo colore e nella barra in basso compaiono **colonna 3 · codice** (la colonna sotto il cursore, col nome dall'intestazione) e il separatore. I pulsanti **Modifica / Affiancato / Tabella** mostrano il file come tabella, in sola lettura, con l'intestazione fissa e le righe sbagliate in giallo (fino a 5.000 righe). In Affiancato un clic su una cella porta il cursore su quel campo; la linea tra testo e tabella si trascina.
- **Altri tipi**: le unità di systemd (`.service`, `.timer`, `.socket`…), `supervisord.conf`, `mosquitto.conf` e i `.conf` a sezioni (come `[program:worker]` di supervisor) si leggono come INI; ci sono anche **Richieste HTTP** (`.http`, `.rest`) e **Twig / Jinja** (`.twig`, `.j2`).
- **Barra in basso**: riga e colonna (clic o ⌃G per andare a una riga), fine riga (LF o CRLF, che vengono mantenuti), indentazione rilevata, tipo di file. Nella barra in alto: a capo automatico, numeri di riga, ricerca con ⌘F, salvataggio con ⌘S.

Il salvataggio segue le stesse regole del caricamento: proprietario, gruppo, permessi e fine riga restano quelli del file.

### Strumenti di testo

**Strumenti** nella barra dell'editor lavora sul testo selezionato (su più selezioni insieme) o, se non c'è selezione, su tutto il file:

- ordinare le righe A→Z o Z→A (i numeri in ordine naturale: `a2` prima di `a10`), invertirle, togliere i duplicati;
- togliere gli spazi a fine riga e le righe vuote;
- MAIUSCOLE, minuscole, Iniziali Maiuscole;
- JSON indentato o su una riga;
- codificare e decodificare in Base64 e per gli URL;
- tab ↔ 4 spazi.

Con del testo selezionato, nella barra in fondo compare quante righe e caratteri contiene.

### Scorciatoie come Sublime Text

| Tasti | Azione |
|---|---|
| <kbd>⌘</kbd> <kbd>D</kbd> | Seleziona anche la prossima occorrenza (più cursori) |
| <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>G</kbd> | Seleziona tutte le occorrenze |
| <kbd>⌘</kbd> clic | Aggiunge un cursore |
| <kbd>⌥</kbd> e trascina | Selezione a colonna: in verticale, un cursore su ogni riga |
| <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>L</kbd> | Un cursore per ogni riga selezionata |
| <kbd>⌘</kbd> <kbd>L</kbd> | Seleziona la riga (ripetuto: anche le successive) |
| <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>D</kbd> | Duplica la riga |
| <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>K</kbd> | Cancella la riga |
| <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>↑</kbd> / <kbd>↓</kbd> (o <kbd>⌥</kbd> <kbd>↑</kbd> / <kbd>↓</kbd>) | Sposta le righe |
| <kbd>⌃</kbd> <kbd>J</kbd> | Unisce la riga successiva (<kbd>⌘</kbd> <kbd>J</kbd> apre la [chat dell'Assistente](104-assistente.md#chat)) |
| <kbd>⌘</kbd> <kbd>/</kbd> | Commenta / scommenta |
| <kbd>⌘</kbd> <kbd>K</kbd> poi <kbd>⌘</kbd> <kbd>U</kbd> / <kbd>⌘</kbd> <kbd>L</kbd> | MAIUSCOLE / minuscole |
| <kbd>⌘</kbd> <kbd>F</kbd> | Cerca e sostituisci |
| <kbd>⌃</kbd> <kbd>G</kbd> | Vai alla riga |

### Vedere e annullare le modifiche

Con modifiche non salvate, **Modifiche** mostra cosa è cambiato rispetto al file com'era all'apertura, come in git: le righe tolte in rosso, quelle nuove in verde. Ogni blocco ha **↶ Annulla modifica**, che lo riporta com'era senza toccare gli altri. Nella barra azzurra:

- frecce ↑ ↓ per passare da una differenza all'altra;
- **Solo le parti cambiate** nasconde le righe uguali;
- **Unica / Affiancata**: nella vista affiancata il testo di confronto sta a sinistra (sola lettura), il file a destra, e la freccia ⇥ in mezzo riporta un blocco;
- **Annulla tutte** rende il testo uguale a quello di confronto (⌘Z per tornare indietro).

Si può continuare a scrivere durante il confronto. Nulla va sul server finché non premi **Salva**.

**Confronta…** usa lo stesso confronto con un altro testo:

- per un `.env`, il `.env.example` della stessa cartella, con l'elenco delle **variabili mancanti** (utile dopo un aggiornamento dell'app);
- **un altro file o un'altra connessione**: per esempio lo stesso file su staging e su produzione;
- dall'elenco dei file, selezionandone due e scegliendo **Confronta i due file** dal tasto destro.

Si salva sempre il file aperto: l'altro file è solo un riferimento.

### Se il file è cambiato sul server

Prima di salvare Skipper controlla se il file è stato modificato sul server dopo che l'hai aperto, da un collega o da un deploy. In quel caso lo dice e propone di **confrontare**: la versione del server diventa il riferimento, le tue modifiche restano e puoi annullarne alcune per tenere quelle del server, poi salvi. In alternativa puoi **sovrascrivere**.

### Cronologia

A ogni salvataggio la versione che viene sovrascritta resta in **Cronologia**: le ultime 30 per file, per 90 giorni. Scegline una per confrontarla con il testo attuale, poi riprendi singoli blocchi o tutto con **Annulla tutte**, e salva. Le versioni stanno **solo su questo Mac**, nel database di Skipper, e possono contenere dati riservati (un `.env` ha le password): non vengono condivise con il team. **Svuota la cronologia di questo file** le cancella.

### Dimensione e schermo intero

- **Zoom**: ⌘+ / ⌘− / ⌘0 ingrandiscono, rimpiccioliscono o riportano al 100% l'elenco dei file o l'editor, a seconda di dove sei. Ci sono anche i pulsanti − % + in basso a destra. Le due dimensioni sono separate e vengono ricordate.
- **Schermo intero** (pulsante ⤢ o ⌃⌘F): l'anteprima occupa tutta la finestra, utile per i confronti affiancati. **Esc** o ⤡ la riportano nel pannello, la **X** la chiude.

### Log e file grandi

I `.log` (es. `storage/logs/laravel.log`) e i file di testo oltre 2 MB si aprono **dalla fine**, cioè dagli ultimi 2 MB, con il cursore sull'ultima riga. Errori in rosso, avvisi in giallo, date e stack trace attenuati. **Inizio / Fine** sceglie quale parte vedere, e il pulsante di aggiornamento rilegge le righe nuove. Una parte di file è in sola lettura: per averlo tutto, scaricalo.

### Immagini e Markdown

- **Immagini** (PNG, JPG, GIF, WebP, SVG, ICO fino a 10 MB): mostrate su sfondo a scacchi con dimensioni in pixel; le icone piccole vengono ingrandite. Un SVG si apre anche come testo con **Come testo**.
- **Markdown** (`README.md`…): **Modifica**, **Affiancato** (editor e anteprima formattata, aggiornata mentre scrivi, che scorrono insieme) o **Anteprima**.

## Git

Se la cartella fa parte di un repository git, nella barra compare il branch (per esempio `⎇ main •3`): un clic apre il pannello [Git](099-git.md) con changes, diff, history, branches e stash.

## Altre azioni

Dal tasto destro: **Rinomina** (F2), **Permessi** (solo SFTP: `644`, `0755` o `rw-r--r--`), **Copia percorso**, **Copia nome** (solo il nome del file, senza cartelle), **Dimensione…** su una cartella (lo spazio che occupa su disco e quanti file contiene, contando anche le sottocartelle; il risultato compare in basso), **Elimina** (anche ⌘⌫; le cartelle con tutto il contenuto, previa conferma), **Nuova cartella**.

Sulle connessioni di **produzione** caricamento, rinomina, copia, compressione, estrazione, permessi, eliminazione e salvataggio chiedono una conferma in più.

## S3

- Le «cartelle» di S3 sono prefissi dei nomi: **Nuova cartella** crea un oggetto vuoto `nome/`, eliminare una cartella elimina tutti gli oggetti al suo interno, rinominare copia e poi elimina.
- Se nella connessione non indichi un bucket, si parte dall'elenco dei bucket dell'account e **Nuova cartella** lì crea un nuovo bucket.
- Con il tunnel SSH l'endpoint viene raggiunto dal server (es. un MinIO installato sul server del cliente) e il certificato viene comunque verificato sul nome vero.
- Non ci sono permessi in stile Unix.
