# Spazio su disco

Quando un disco si riempie, **Spazio su disco** mostra cosa lo occupa e cosa si può liberare, sui server e su [Questo Mac](093-questo-mac.md). Skipper qui legge e basta: non cancella mai niente da solo. I comandi di pulizia li scrive nel terminale e li esegui tu con Invio, oppure passi la situazione a Claude Code, che propone e aspetta la tua conferma.

## Dove si apre

- In **Host** del server: un clic sul riquadro **Disco più pieno** o su una riga della tabella **Dischi**, poi **Avvia** (con **con sudo**, se serve) nel riquadro che spiega cosa esegue sul server ([prima di avviare un'analisi](098-sistema-e-servizi.md#prima-di-avviare-un-analisi)). Il pannello si apre in basso, al posto del log, e si ridimensiona trascinando il bordo superiore.
- Nella [Dashboard](11-multi-cliente.md#dashboard): un clic su **disco N%** nella scheda del server apre Host con il disco più pieno.
- In **Questo Mac**: **Host** → la tessera **Disco più pieno** (o ⌘K → «Spazio su disco di Questo Mac»), che parte dalla cartella utente. In alto si sceglie un altro disco.

## Cartelle

La tabella elenca le sottocartelle dalla più grande, con la percentuale sul totale. Un clic su una cartella la analizza a sua volta, e il percorso in alto (o la riga **..**) riporta indietro. Le cartelle già viste si riaprono subito, senza rileggere il disco; **Aggiorna** le rilegge. Sotto ci sono i **file grandi** (da 100 MB in su) della cartella e i file sciolti, che non stanno in nessuna sottocartella. Con il tasto destro su una cartella: aprila nei File o nel terminale, copia il percorso, oppure chiedi a Claude Code di quella cartella.

L'analisi usa `du` sul filesystem del disco scelto: le cartelle montate da altri dischi non vengono contate. Gira con la priorità più bassa (`nice`, `ionice`) per non rallentare la produzione e si ferma dopo 2 minuti. In quel caso un avviso dice che le dimensioni sono più basse del vero: scendi in una sottocartella per avere i dettagli. **Annulla** smette di aspettare e torna alla cartella di prima; l'analisi già partita si ferma comunque entro i 2 minuti.

### Con sudo

Senza sudo l'utente SSH non legge alcune cartelle, spesso proprio le più grandi (`/var/lib/docker`, `/root`, i log di sistema). Skipper le conta e lo dice: **Riprova con sudo**, oppure la casella **con sudo**, rifà l'analisi come root. La password sudo si chiede come per le [azioni sui servizi](09-server-e-code.md#azioni-sui-servizi), e con **Ricorda** poi basta Touch ID. Anche con sudo l'analisi resta in sola lettura. Su Questo Mac non si usa sudo.

## Cosa si può liberare

La scheda cerca lo spazio recuperabile che si conosce già, con una stima e il comando per liberarlo. **Guarda la cartella aperta in Cartelle**: in alto c'è lo stesso percorso, cliccabile, così scendi nella cartella che ti interessa e vedi cosa si può togliere lì. Compare quello che sta dentro la cartella, e anche quello che la contiene (aperta `/var/log/nginx`, restano i log ruotati di `/var/log`). Alla radice del disco si vede tutto, come prima; sul Mac alla radice i progetti si cercano nella cartella utente. I collegamenti simbolici non contano: `/lib/modules` e `/usr/lib/modules` sono la stessa cartella.

Dentro una cartella, oltre alle voci della tabella, Skipper cerca fino a 5 livelli sotto:

- cartelle `target/` di Cargo e `node_modules` dei progetti, anche sui server (lì `node_modules` è sempre «attenzione»: può servire all'app in esecuzione);
- log ruotati più vecchi di 7 giorni (`app.log.1`, `app.log.2.gz`, `app.log-20250101`) e file `.log` oltre 500 MB, tranne dentro `/var/log`, che ha già la sua voce.

La ricerca dura al massimo un minuto circa, a bassa priorità; i risultati di ogni cartella restano finché il pannello è aperto, **Analizza di nuovo** li rifà. Mostra solo quello che supera i 50 MB, dal più grande. Sul Mac i `node_modules` compaiono solo se superano i 150 MB, al massimo gli 8 più grandi, e mai quelli dentro cartelle nascoste (come `~/.config`), che sono strumenti installati e non progetti. Per l'archivio di pnpm la cifra è quella dell'intero archivio: `pnpm store prune` toglie solo i pacchetti che nessun progetto usa più.

| Sui server | Su Questo Mac |
|---|---|
| Cache di build, immagini, container fermi e volumi di Docker | Cartelle `target/` di Cargo e `node_modules` dei progetti |
| Journal di systemd oltre i 500 MB | Cache degli IDE JetBrains, di npm, di pnpm, di Homebrew |
| Cache dei pacchetti apt | DerivedData di Xcode, Docker Desktop |
| Log ruotati in `/var/log` più vecchi di 7 giorni | Versioni vecchie dei browser di Playwright |
| Kernel vecchi, core dump | Cestino, sorgenti scaricati dei crate Rust |
| Log Laravel più vecchi di 30 giorni, `laravel.log` oltre 500 MB | |

Ogni voce ha un'etichetta:

- **sicuro**: si rigenera da solo, al massimo la prossima build sarà più lenta.
- **attenzione**: controlla prima, perché si perdono dati o storico, oppure perché il comando toglie più di quanto sembra.

Per container fermi e volumi Docker il comando proposto elenca e basta: i volumi contengono dati, quindi vanno tolti uno per uno, dalla scheda [Docker](095-docker.md).

**Scrivi nel terminale** apre un nuovo terminale del server, o del Mac, con il comando già scritto ma non eseguito: lo controlli e premi Invio. Sui server di produzione vale come ogni altro comando del terminale. Senza sudo alcune stime (journal, log) possono essere più basse del vero.

## Indaga con un agente

**Indaga con un agente** (su Questo Mac **Apri Claude Code qui**) passa all'agente quello che Skipper ha trovato: il disco, le cartelle più grandi analizzate e lo spazio recuperabile.

- **Su un server** si apre una [Nuova indagine](103-agenti.md) già compilata, che avvii come al solito sull'agente del server oppure su Claude Code del Mac. L'agente analizza, propone i comandi uno per uno con lo spazio che liberano e non cancella niente senza la tua conferma: valgono le regole e i controlli degli [agenti](103-agenti.md).
- **Su Questo Mac** si apre un nuovo terminale locale con `claude` e la situazione come primo messaggio. Premi Invio per avviarlo.
