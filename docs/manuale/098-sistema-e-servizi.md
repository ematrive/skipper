# Sistema e servizi

Due analisi di **Host** completano i riquadri: **Sistema**, dal riquadro **Uptime**, e **Diagnosi dei servizi**, dal riquadro **Servizi in errore**. Come [CPU e memoria](097-cpu-memoria.md) e lo [spazio su disco](096-spazio-disco.md), si aprono nel pannello in basso, che si ridimensiona trascinando il bordo superiore. Leggono e basta, senza sudo, e **Aggiorna** le rilegge.

## Prima di avviare un'analisi

Un clic su un riquadro di Host (o su **disco N%**, **carico N×** e **mem. libera N%** nella [Dashboard](11-multi-cliente.md#dashboard)) non avvia subito l'analisi. Prima si apre, sotto il riquadro, un riquadro che spiega:

- cosa mostra l'analisi;
- **cosa esegue sul server**: i comandi, quanto durano, a che priorità, se usano sudo;
- sui server di produzione, che l'analisi gira sulla macchina dei clienti.

**Avvia** la fa partire, **Annulla** (o Esc) no. Per lo spazio su disco, la casella **con sudo** fa leggere anche le cartelle protette. Con **Non chiedere più** quell'analisi partirà subito le volte successive, e solo quella. In [Impostazioni → Avvio e comportamento](14-impostazioni.md#avvio-e-comportamento), **Spiega le analisi di Host prima di avviarle** ha una casella per ogni analisi: spuntata, il riquadro compare; senza spunta, l'analisi parte subito. Lì si rimette la spunta tolta con «Non chiedere più», o la si toglie in anticipo.

Con un'analisi già aperta, un clic su un altro disco o su un altro riquadro di CPU e memoria la aggiorna senza chiedere di nuovo. In **Questo Mac** le schede Disco e CPU e memoria partono senza riquadro: girano sul tuo computer.

## Sistema

**Sistema** risponde a «il server è a posto?»:

- **Avvii**: da quanto è acceso e gli ultimi avvii, con **come è finito** ciascuno. «Spento regolarmente» vuol dire che è stato spento o riavviato normalmente; **di colpo** vuol dire che si è fermato senza spegnersi, per mancanza di corrente, un blocco o un riavvio forzato dal fornitore. Lo dice `last`. Dove manca, gli avvii vengono dal journal, che dice quando ma non come sono finiti.
- **Riavvio e kernel**: se un aggiornamento chiede un riavvio (`/var/run/reboot-required`) e quali pacchetti lo chiedono, il kernel in uso e quello più nuovo installato, che si attiva al prossimo riavvio.
- **Aggiornamenti**: i pacchetti in attesa, prima quelli di **sicurezza**, con la versione installata e quella nuova. Il conteggio usa l'ultimo elenco scaricato dal server (`apt list --upgradable`): Skipper non scarica niente, e dice quanti giorni ha l'elenco. Solo su Debian e Ubuntu.
- **Aggiornamenti automatici e orologio**: se `unattended-upgrades` è attivo, le sue ultime righe di log, e se l'orologio è sincronizzato via NTP, con il fuso orario.

Gli avvisi segnalano:

- il riavvio necessario o un kernel nuovo non in uso;
- gli aggiornamenti di sicurezza in attesa;
- un elenco dei pacchetti vecchio;
- gli aggiornamenti automatici spenti;
- gli avvii finiti di colpo;
- l'orologio non sincronizzato.

Dove serve c'è un comando, che **Scrivi nel terminale** prepara senza eseguirlo. Skipper non installa e non riavvia niente.

## Diagnosi dei servizi

**Diagnosi dei servizi** mostra ogni unità in errore (servizi, ma anche timer e mount) e ogni servizio che resta «attivo» ma si riavvia di continuo. Per ognuna:

- **perché si è fermata**, in parole, dall'esito che registra systemd:
  - il codice di uscita, con il significato dei più comuni (203: eseguibile non trovato, 217: utente inesistente…);
  - ucciso a forza o andato in crash;
  - memoria esaurita;
  - tempo scaduto;
  - **troppi tentativi** (`start-limit-hit`): systemd ha smesso di riavviarla, e serve **Azzera errore** prima di **Avvia**;
- da quando, i riavvii, e se il kernel l'ha uccisa per **memoria esaurita**;
- le **ultime 30 righe del log**: un clic sul nome le apre o le chiude.

I pulsanti sono le solite [azioni sui servizi](09-server-e-code.md#azioni-sui-servizi), con sudo e conferma: **Log in tempo reale**, **Avvia** o **Riavvia**, **Azzera errore** (`systemctl reset-failed`). Ci sono anche **CPU e memoria**, quando c'entra la memoria, e **Indaga con un agente**, per una unità o per tutte, con perché si sono fermate e le righe di log.

In fondo ci sono i **processi uccisi per memoria esaurita** negli ultimi 7 giorni, con il servizio o il container a cui appartenevano. Se l'utente SSH non è nel gruppo `adm` o `systemd-journal`, log e messaggi del kernel non si leggono, e un avviso propone il comando per aggiungerlo.

Il riquadro **Servizi in errore** conta solo i servizi dell'elenco di Host. La diagnosi guarda tutte le unità, quindi può trovarne di più.
