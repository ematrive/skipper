# CPU e memoria

Quando un server rallenta o la memoria finisce, **CPU e memoria** mostra chi usa la CPU e la RAM e se è un problema, sui server e su [Questo Mac](093-questo-mac.md). Si aggiorna ogni 3 secondi, solo mentre il pannello è aperto e visibile. Skipper qui legge e basta: non ferma, non riavvia e non uccide niente. I comandi li scrive nel terminale e li esegui tu con Invio, oppure passi la situazione a Claude Code.

## Dove si apre

- In **Host** del server: un clic sul riquadro **Carico**, **Memoria usata** o **Swap usato**, poi **Avvia** nel riquadro che spiega cosa esegue sul server ([prima di avviare un'analisi](098-sistema-e-servizi.md#prima-di-avviare-un-analisi)). Da Memoria e Swap la tabella è già ordinata per memoria. Il pannello si apre in basso, al posto del log o dello [spazio su disco](096-spazio-disco.md), e si ridimensiona trascinando il bordo superiore.
- Nella [Dashboard](11-multi-cliente.md#dashboard): un clic su **carico N×** o **mem. libera N%** nella scheda del server.
- In **Questo Mac**: **Host** → le tessere **Carico**, **Memoria usata** o **Swap usato** (o ⌘K → «CPU e memoria di Questo Mac»).

**Pausa** ferma la lettura e lascia sullo schermo l'ultima. La lettura si ferma da sola anche quando passi a un'altra scheda, e riparte quando torni.

## Riepilogo

La colonna a sinistra, ridimensionabile, mostra come sono divise la CPU e la memoria:

- **CPU**: la quota della macchina intera usata dai programmi, dal sistema, in **attesa disco** (processi fermi in lettura o scrittura) e lo **steal**, cioè la CPU che l'hypervisor della VPS dà ad altre macchine. Uno steal alto vuol dire che il server rallenta per colpa del fornitore, non dei processi. Sotto ci sono il carico e il numero di core.
- **Memoria**: programmi, memoria condivisa e tmpfs, kernel, cache dei file e memoria libera. **Disponibile** è la memoria libera più la cache che il kernel restituisce quando serve. Per questo una «memoria usata» alta non è un problema se è quasi tutta cache, e il riquadro di Host la conta già così. Sul Mac la divisione è quella di Monitoraggio Attività (app, wired, compressa, cache), con la **pressione** della memoria.
- **In attesa negli ultimi 10 s**: sui kernel che lo forniscono (PSI), la quota di tempo in cui qualche processo ha aspettato la CPU, la memoria o il disco.

## Processi

La tabella raggruppa i processi per chi li ha avviati:

- sui server, il **servizio systemd** (php8.2-fpm, mysql, i worker delle code…), il **container Docker** o le **sessioni** di un utente SSH;
- sul Mac, l'**app**: tutti gli «Helper» di Chrome stanno in una riga sola.

Un clic su un gruppo mostra i suoi processi; **Tutti i processi** li elenca senza gruppi. Un clic sulle intestazioni **CPU** e **Memoria** cambia l'ordine. La CPU è quella di `top`: 100% è un core intero, quindi un gruppo con più processi può superare il 100%. La memoria è la RSS: la memoria condivisa fra i processi di un gruppo (per esempio l'opcache di PHP-FPM) viene contata più volte. I thread del kernel sono nascosti: la casella **kernel** li mostra.

Con il tasto destro su un gruppo o su un processo:

- **Log del servizio**, che si apre al posto del pannello;
- **Apri in Docker**, per i container;
- **Segui con top nel terminale**, per un processo;
- **Copia** il PID, il comando o il nome;
- **Indaga con un agente** su quel gruppo o processo (su Questo Mac **Apri Claude Code su questo gruppo / processo**).

## Avvisi

Sotto il riepilogo Skipper segnala quello che riconosce, con una spiegazione e, quando serve, un comando per controllare o correggere. **Scrivi nel terminale** apre un nuovo terminale con il comando già scritto ma non eseguito: lo controlli e premi Invio.

| Sui server | Su Questo Mac |
|---|---|
| Memoria quasi finita, con i gruppi che ne usano di più | Pressione della memoria alta o critica |
| Nessuno swap con poca memoria (comando per creare `/swapfile`) | Molto swap in uso |
| Swap usato per più di metà | Un'app che usa più di un quarto della RAM |
| Steal alto: CPU tolta dal fornitore della VPS | Processo al massimo da molto tempo |
| Carico oltre 2× i core, con la quota di attesa disco | Processi zombie |
| Processo al massimo della CPU da molto tempo (un ciclo infinito, un job bloccato) | |
| Processi zombie, con il padre | |
| PHP-FPM: i figli massimi per la memoria di un figlio superano la RAM | |
| Redis senza `maxmemory`, quando la sua configurazione è leggibile | |
| MySQL/MariaDB oltre metà della RAM | |
| Molta memoria in tmpfs o trattenuta dal kernel | |

Un processo «al massimo da molto» è uno che ora usa almeno un core intero e che ha usato la CPU per gran parte della sua vita. Per accorgersene non serve tenere aperto il pannello.

## Indaga con un agente

**Indaga con un agente** (su Questo Mac **Apri Claude Code qui**) passa all'agente la situazione: CPU, memoria, i gruppi e i processi più pesanti e gli avvisi.

- **Su un server** si apre una [Nuova indagine](103-agenti.md) già compilata. L'agente analizza e propone le modifiche una per una, ma non riavvia, non ferma e non cambia configurazioni senza la tua conferma.
- **Su Questo Mac** si apre un nuovo terminale locale con `claude` e la situazione come primo messaggio. Premi Invio per avviarlo.
