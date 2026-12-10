# Server condivisi con il team

Un server segnato **Condiviso con il team** compare, con tutte le sue risorse, su tutti i computer dei colleghi collegati al team, password comprese. Basta crearlo una volta: chi lo modifica (o aggiunge, modifica, elimina una sua risorsa) lo aggiorna per tutti.

Non servono account. Per accedere bastano due cose:

- la propria **chiave SSH autorizzata** sul server che ospita l'archivio: un server SSH condiviso dal team (per esempio l'utente `deploy` di `team-server`), raggiungibile anche attraverso una VPN;
- la **passphrase del team**, uguale per tutti.

## Come funziona

I server condivisi stanno in una cartella sul server (per esempio `~/skipper-shared`, sottocartella `srv`), un file per server con le sue risorse. Ogni file è **cifrato** con una chiave ricavata dalla passphrase del team: sul server non si legge nulla in chiaro, né le password né i nomi dei clienti o gli indirizzi.

Skipper tiene una copia di ogni server condiviso sul tuo computer e la aggiorna:

- all'avvio;
- ogni due minuti, e quando torni sulla finestra di Skipper;
- quando premi <kbd>↻</kbd> accanto a «Team», in fondo alla barra laterale.

Quando arrivano novità compare un avviso in basso, ad esempio «Team: 1 nuova, 2 aggiornate». I server condivisi hanno l'icona del team nella barra laterale e il badge **TEAM** nell'intestazione.

Se il server non è raggiungibile (VPN spenta) Skipper continua a funzionare con le copie locali e in fondo alla barra laterale mostra «Team non raggiungibile».

## Cosa resta personale

Di un server condiviso **non** vengono condivisi:

- il modo in cui **tu** entri via SSH: ssh-agent oppure il percorso del tuo file chiave, e la passphrase della chiave. Ogni collega usa la propria chiave; chi riceve un server nuovo parte da ssh-agent e può cambiarlo nel form, senza toccare la versione dei colleghi;
- le risorse **SQLite**, che puntano a un file sul tuo computer: restano solo sul tuo;
- la cronologia delle risposte e i controlli di salute delle [richieste API](094-api.md#condivisione-con-il-team). Le richieste, le cartelle e gli ambienti invece viaggiano con il server;
- delle [indagini](103-agenti.md#indagini-condivise-con-il-team), il testo originale della segnalazione e il collegamento a Gmail. Il resto (cosa riceve l'agente, screenshot, storia, stato ed esito) va al team, nella sottocartella `inv` dell'archivio, cifrato come i server.

Le [richieste da helpdesk](103-agenti.md#richieste-da-helpdesk) (mail del cliente riconosciute da Claude, chi le ha prese) vanno al team nella sottocartella `req`, cifrate, anche quando il server non è condiviso; con il testo mascherato e senza l'indirizzo del mittente.

Se invece il server SSH del cliente usa una **password**, quella è del server e viene condivisa (cifrata) come la password del database.

## Configurare il team

### La prima volta (una sola persona)

1. In fondo alla barra laterale premi **Condividi con il team**.
2. Inserisci **Server dell'archivio** (es. `team-server`), **Utente SSH** (es. `deploy`), **Cartella sul server** (es. `~/skipper-shared`) e il tuo nome, che i colleghi vedono come «ultima modifica». I campi partono vuoti: non c'è un server predefinito.
3. Scegli una **passphrase del team** di almeno 12 caratteri e premi **Crea archivio team**.
4. Salva la passphrase nel gestore password del team e comunicala ai colleghi. **Non è recuperabile**: senza di lei i server condivisi non si leggono più.

### Gli altri colleghi

1. Assicurati che la tua chiave SSH pubblica sia in `~/.ssh/authorized_keys` dell'utente del server dell'archivio (nell'esempio `deploy@team-server`). Prova da Terminale con `ssh deploy@team-server`.
2. In fondo alla barra laterale premi **Condividi con il team**, inserisci server, utente e cartella dell'archivio (gli stessi del collega che l'ha creato) e scrivi il tuo nome.
3. Inserisci la passphrase del team e premi **Collega**: i server condivisi compaiono subito.

Alla prima connessione al server dell'archivio Skipper chiede di confermare la sua chiave SSH, come per gli altri server.

La chiave del team viene salvata nel Portachiavi di macOS. La passphrase invece non viene salvata.

## Condividere un server

Nel form del server, sezione «Sicurezza e condivisione», spunta **Condiviso con il team** e premi **Salva**. Il server, con le sue risorse, viene scritto subito nell'archivio: se l'archivio non è raggiungibile il salvataggio non riesce e non cambia nulla. Da quel momento ogni risorsa aggiunta, modificata o eliminata su quel server viene aggiornata anche per il team.

Togliendo la spunta il server viene rimosso dal team. Ai colleghi sparisce alla sincronizzazione successiva; sul tuo computer resta privato.

**Elimina server** (o **Elimina** su una sua risorsa) su un server condiviso elimina **per tutti**.

> [!NOTE]
> Dalla versione 1.5 l'archivio contiene server invece di connessioni singole (sottocartella `srv`): le connessioni condivise con le versioni precedenti (sottocartella `conn`) non vengono più lette. Dopo l'aggiornamento ricondividi i server dal form; la vecchia cartella `conn` si può cancellare.

## Modifiche in contemporanea

Se un collega ha modificato lo stesso server dopo la tua ultima sincronizzazione, al salvataggio Skipper ti dice chi l'ha cambiata e quando. Puoi scegliere tra:

- **Sovrascrivi**: vale la tua versione;
- **Annulla**: le tue modifiche vengono scartate e si carica la versione del team.

## Scollegare un computer

Nella finestra del team il pulsante con la freccia di uscita, accanto a **Sincronizza**, rimuove la chiave del team dal Portachiavi. I server condivisi restano sul computer come server privati; l'archivio sul server non viene toccato.

Se cambi server o cartella dell'archivio, il computer viene scollegato automaticamente: un'altra cartella è un altro archivio.

## Quando un collega lascia il team

1. Togli la sua chiave pubblica da `~/.ssh/authorized_keys` dell'utente del server dell'archivio: senza accesso SSH non può più leggere l'archivio.
2. Se conosceva la passphrase e aveva una copia dei file, cambia le password dei database più sensibili.

Skipper per ora non permette di cambiare la passphrase del team. Per farlo bisogna spostare la cartella dell'archivio sul server, creare un nuovo archivio con la nuova passphrase e condividere di nuovo le connessioni.
