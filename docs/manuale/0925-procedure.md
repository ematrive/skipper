# Procedure

Le **Procedure** sono le operazioni standard da fare sui server, come «crea un nuovo utente nell'applicazione», scritte una volta e poi eseguite da Skipper passo per passo, sempre allo stesso modo. Sono file di testo in un **repository git condiviso dal team**: si rivedono, si versionano e si aggiornano quando cambia l'applicazione o il sistema operativo dei server.

Si aprono da **Procedure** nella barra laterale (cartella **Produzione**), da ⌘K, o dalla Home di un server con la scheda **Procedure** (il server è già scelto). Prendono il posto dei Runbook: vedi [Dai Runbook alle Procedure](#dai-runbook-alle-procedure).

## Il repository

Le procedure stanno nella cartella `procedure/` di un repository git del team (per esempio quello dei ruoli Ansible), un file `.toml` per procedura, organizzate in sottocartelle anche su più livelli (per esempio `app/utenti/`). Skipper scarica il repository su questo Mac la prima volta che apri Procedure e lo aggiorna (`git pull`) ogni volta che la riapri, prima di ogni **Esegui…** e quando premi **Aggiorna** (⟳). L'aggiornamento non tocca le tue modifiche non pubblicate. Usa le tue chiavi SSH e il tuo ssh-agent: se git chiede una password o una passphrase, Skipper mostra l'errore con **Apri nel terminale**.

L'ingranaggio in alto apre le impostazioni (il pulsante col nome del branch, nella riga sotto, apre il [pannello Git](099-git.md) come nei File):

- **Indirizzo del repository** (es. `git@example.com:team/procedure.git`; parte vuoto e va inserito, altrimenti Skipper segnala che manca l'indirizzo) e **branch** (di solito `main`). Se cambi il branch, al salvataggio la copia locale passa al nuovo branch (per provare procedure non ancora su `main`); se ci sono modifiche non pubblicate che andrebbero perse, git si rifiuta e l'errore lo dice.
- **Cartella delle procedure** dentro il repository (`procedure`).
- **Copia locale**: vuota, Skipper tiene la sua copia nella propria cartella; puoi indicare un clone che hai già (es. `~/projects/procedure`).

Sotto il titolo vedi il branch e il commit della copia locale e, in arancione, le procedure modificate e non ancora pubblicate.

## Leggere e modificare

A sinistra ci sono le procedure **Condivise**, quelle del repository del team, ad albero con le loro cartelle (un clic sulla cartella la apre o la chiude), e le **Bozze su questo Mac**. Una procedura ha tre schede:

- **Passi**: cosa fa, i dati che chiede, i controlli prima di partire, i passi con i loro comandi e il messaggio finale.
- **Modifica**: il file TOML, con il controllo dal vivo (**File valido** o l'errore). **Salva** scrive il file nella copia locale del repository (o la bozza).
- **Storico**: le esecuzioni fatte da questo Mac, con esito, server, versione e commit della procedura, e il rapporto.

Il **+** accanto a Condivise o Bozze crea una procedura nuova da un modello; per una condivisa chiede anche la **cartella**, proponendo quella della procedura selezionata (il **+** che compare passando su una cartella propone quella). **Duplica** ne fa una bozza; **Elimina** la toglie.

### Cartelle

Per spostare una procedura **trascinala** su una cartella, o sul titolo **Condivise** per metterla in cima; le cartelle chiuse si aprono se ti fermi sopra un attimo. Col tasto destro, **Sposta in…** elenca le cartelle e **Nuova cartella…** ne crea una (livelli separati da `/`, per esempio `app/macchine`; minuscole, cifre, `-` e `_`). Lo spostamento è un `git mv` nella tua copia: arriva al team quando lo pubblichi, e nel pannello Git compare come file rinominato. Una cartella esiste finché contiene almeno una procedura. L'id di una procedura resta unico in tutte le cartelle.

### Pubblicare

Una modifica salvata è solo sulla tua copia. Per farla arrivare al team apri il [pannello Git](099-git.md) col pulsante del branch sotto il titolo (o il link «da pubblicare») e fai commit e push come per qualsiasi repository. Una bozza va prima spostata tra le condivise con **Condividi**, che chiede in quale cartella metterla.

## Eseguire

**Esegui…** apre il pannello di esecuzione a destra:

1. **Server**: quello su cui lavorare; scrivi nel menu per cercarlo per nome, cliente o tag (frecce e Invio per sceglierlo). Le procedure che leggono dati dal server (per esempio i ruoli ammessi da un'applicazione) si eseguono su un server alla volta; quelle con soli comandi possono andare su più server, uno dopo l'altro.
2. **Controlli**: Skipper legge dal server quello che serve al modulo e verifica le condizioni (per esempio la versione dell'applicazione). Se un controllo fallisce, la procedura non parte e il messaggio dice perché.
3. **Dati**: il modulo della procedura, con i menu riempiti dal server. Alcuni campi si compilano da soli finché non li modifichi (lo username dal nome e cognome).
4. **Esegui** mostra l'elenco esatto dei comandi e chiede conferma, con l'avviso rosso sui server di **produzione** (salvo le procedure con `production = "allow"`, che chiedono la conferma normale; `production = "forbid"` non si esegue in produzione). Una bozza o un file non pubblicato viene segnalato.

**Prova senza scrivere** (accanto a Esegui, su un server alla volta) fa tutto quello che precede le scritture: legge dal server, controlla i dati e le condizioni ed esegue i passi di sola lettura con cui comincia la procedura, per esempio il controllo a vuoto dell'API in una procedura che [crea un utente](#esempio-creare-un-utente-via-api). Sotto vedi l'esito di ogni passo provato e, in grigio, quelli che una vera esecuzione farebbe dopo. Sul server non cambia nulla: la password generata per la prova viene buttata. Se cambi un dato l'esito sparisce, e la prova va rifatta.

I passi partono uno alla volta, con l'output dal vivo (un clic sul passo lo apre). Un passo **sudo** chiede la password di sudo se serve, con lo stesso riquadro delle [azioni sui servizi](09-server-e-code.md#azioni-sui-servizi): con **Ricorda per questo server** (selezionata di partenza) le volte successive basta Touch ID, senza resta in memoria 15 minuti; un passo di **conferma** si ferma finché non premi **Continua**. **Ferma** interrompe la procedura e anche il comando in corso sul server: se stava scrivendo, controlla sul server cosa ha fatto prima di rilanciare.

Alla fine:

- **Copia il rapporto** dà il riassunto in Markdown, con gli output dei passi falliti.
- Se un passo è fallito, **Riprendi dal passo N** riparte da lì con gli stessi dati, finché Skipper resta aperto: per esempio dopo aver sistemato a mano la causa sul server. Le procedure con [passi sempre eseguiti](#passi-sempre-eseguiti) non si riprendono: la pulizia ha già disfatto quello che preparavano i primi passi, e si rilanciano da capo.
- Con **pubblica l'esito su ntfy** l'esito va sui [topic ntfy](11-multi-cliente.md#ntfy) del server.

### Quando un passo fallisce

Il passo fallito si apre da solo, con il motivo, il codice di uscita e l'output. Poi:

- **Analisi automatica**: se Claude Code è installato sul Mac e l'[Assistente](104-assistente.md) è acceso, si apre da solo il pannello dell'Assistente con il rapporto e l'output del passo fallito. Claude non esegue nulla. La prima riga della risposta dice che tipo di errore è: *riprova* (passeggero, basta rilanciare), *correggi i dati*, *correggi la procedura*, *problema esterno* (per esempio un pacchetto che il repository non trova) o *serve indagine*. Seguono la causa e cosa fare. Le parti segrete arrivano già mascherate. L'analisi automatica si spegne dall'ingranaggio delle Procedure: togli **Analizza gli errori con Claude**. Il pulsante **Analizza l'errore** la rilancia a mano.
- **Riprova** esegue di nuovo la procedura dall'inizio con gli stessi dati, chiedendo la solita conferma. Serve per gli errori passeggeri, o dopo aver sistemato la causa.
- **Indaga con Claude Code** (procedure su un server) apre Claude Code nel terminale di Questo Mac, collegato al server con gli strumenti di Skipper, come in un'[indagine](103-agenti.md#indagine-con-claude-code-del-mac). Claude legge il rapporto, controlla log, container e configurazione, e propone la correzione. I comandi che non sono semplici letture li approvi tu, uno per uno. L'indagine resta tra le Indagini del server. Serve l'accesso degli agenti attivo sul server.

Ogni passo che modifica qualcosa su un server di produzione finisce nel [registro produzione](12-sicurezza.md#registro-produzione).

### Password e segreti

Una procedura può generare una password (per esempio quella iniziale di un nuovo utente). La password:

- passa al server solo sullo **standard input** del comando, mai sulla riga di comando (dove la vedrebbero `ps` e la cronologia della shell);
- è nascosta (`••••`) nell'output dal vivo, nel rapporto, nello storico, nel registro produzione e in ntfy;
- compare solo nel **testo finale per il cliente**, che Skipper **non salva**: copialo con **Copia il testo** o aprilo con **Apri in Mail**. Prima di chiudere il pannello con il testo ancora aperto, Skipper chiede conferma; mentre una procedura è in corso il pannello non si chiude.

Un segreto può anche essere scritto da te nel modulo, per esempio il **PIN** di un operatore: è nascosto allo stesso modo, e Claude Code non può indicarlo (la procedura parte senza, oppure la esegui da Skipper). Se la procedura chiede un formato, per esempio «almeno 6 cifre», Skipper lo controlla prima di partire e il messaggio dice cosa serve.

## Esempio: creare un utente via API

Un caso tipico è creare un utente in un'applicazione web attraverso la sua API, per esempio con una procedura **Nuovo utente** (`utente-nuovo`). Chiede nome, cognome, email, username, lingua e ruoli, con i menu riempiti dal server; la password la genera Skipper. I passi:

1. Legge dal `.env` dell'app l'indirizzo (`APP_URL`) e il token dell'API, e dall'API i valori ammessi (lingue, ruoli…).
2. Controlla le condizioni, per esempio la versione dell'applicazione o che gli utenti si gestiscano su quel server e non su un altro: se non tornano, la procedura si ferma.
3. **Controlla i dati** senza scrivere niente, se l'API lo permette (per esempio la stessa richiesta con `dry_run=1`): se l'utente esiste già, o l'email è di un altro utente, si ferma qui.
4. **Crea l'utente** con i ruoli scelti.
5. Prepara il **testo per il cliente** con indirizzo, utente e password.

Serve il percorso dell'app Laravel del server (Modifica server). L'API si chiama **dal server stesso**, attraverso SSH: non serve che sia raggiungibile da internet. Allo stesso modo si scrivono procedure per creare altri oggetti (una macchina, un prodotto…): il formato è spiegato in [Il file della procedura](#il-file-della-procedura).

## Con Claude Code del Mac

Invece di compilare il modulo, puoi affidare una procedura a **Claude Code** sul Mac, per esempio per creare tutti gli utenti di un elenco in Excel o le macchine di un PDF:

1. Scegli la procedura, premi **Esegui…** e scegli il server.
2. Attiva **Usa Claude Code del Mac** (spento di partenza; c'è solo se Claude Code è installato su questo Mac).
3. Scrivi **cosa deve fare** e aggiungi i **file** (trascinali dal Finder o con **Aggiungi…**): fogli Excel o CSV, PDF, immagini, testo.
4. **Avvia Claude Code**: parte nel [terminale di Questo Mac](092-terminale.md), in una cartella con la tua richiesta e una copia dei file.

Claude Code legge i file e, attraverso Skipper, vede le procedure del repository e i valori ammessi sul server (ruoli, categorie, tipologie…). La procedura scelta è il punto di partenza: se la richiesta lo chiede ne usa anche altre (per esempio prima le macchine, poi gli utenti). Prepara i dati, li **controlla a vuoto** sul server e, se qualcosa manca o non torna, **te lo chiede nel terminale**; per i comandi che non ha già il permesso di usare (per esempio python per leggere un Excel) chiede a te.

Quando ha preparato tutto, Skipper mostra il **lotto**: tutte le esecuzioni, con i dati e l'esito del controllo. Con **Approva ed esegui** (una volta sola; sui server di produzione con una conferma in più) Skipper le esegue in ordine come se le avessi lanciate tu: storico, registro produzione, password generate. Con **Rifiuta…** puoi scrivere a Claude cosa correggere; con **Rispondi…** gli fai una domanda o una precisazione («da dove arrivano i dati?») senza rifiutare: non parte niente, Claude risponde e, se serve, ripropone il lotto.

Il pannello **Procedure di Claude Code** a destra (ridimensionabile) mostra l'avanzamento, **Ferma** per interrompere, e i **Messaggi da inviare** con le password: come il testo finale di una procedura, non vengono salvati e restano finché premi **Fatto** o chiudi il pannello.

Lo stesso si può fare dal Claude Code dei tuoi progetti, senza partire da **Esegui…**: con l'[Accesso da Claude Code](103-agenti.md#accesso-da-claude-code) e l'interruttore **Procedure** acceso, gli chiedi «con Skipper, crea su cliente-uno gli utenti di questo Excel». Il lotto arriva nello stesso pannello, da approvare allo stesso modo.

Claude Code non vede mai le password né il token dell'API e sul server non scrive da solo: attraverso Skipper ha solo gli strumenti delle procedure, e le scritture passano dal lotto che approvi. Sul Mac legge i file della sua cartella; ogni comando (per esempio python per un Excel) te lo chiede prima, anche se nelle tue impostazioni di Claude Code è sempre permesso. Nel lotto, una procedura ancora in **bozza** o con modifiche **non pubblicate** è segnalata. Chiudendo la scheda del terminale l'accesso finisce e la cartella viene cancellata.

## Il file della procedura

Un file `procedure/<id>.toml`, dove `<id>` (minuscole, cifre e trattini) è anche il campo `id`:

```toml
format = 2
id = "esempio"
version = "1.0.0"
title = "Esempio"
description = "A cosa serve."
requires_app = true          # serve il percorso dell'app (passi artisan, {app})
production = "confirm"       # confirm (predefinito), forbid, allow

[[params]]                   # i dati chiesti nel modulo
name = "email"
label = "Email"
type = "email"               # string, text, email, bool, enum, multi, password

[[sources]]                  # letture dal server per il modulo e i controlli
id = "options"
kind = "artisan"
command = "app:user-options --json"
capture = "json"

[[preconditions]]
title = "Utenti gestiti qui"
value = "{{options.auth_mode}}"
equals = "local"
message = "Su questo server gli utenti si gestiscono altrove."

[[steps]]
id = "crea"
title = "Crea"
kind = "artisan"             # command, sudo, artisan, confirm
command = "app:qualcosa {{email|arg:--email=}} --json"
capture = "json"
expect = { json = { status = "created" } }

[message]                    # alla fine, mai salvato
body = "Fatto per {{email}}"
```

Con l'API dell'applicazione (`format = 2`):

```toml
[[sources]]
id = "env"
kind = "env"                 # il .env dell'app: {{env.APP_URL}}

[[sources]]
id = "meta"
kind = "api"                 # GET, risposta JSON in {{meta.…}}
path = "/api/v1/meta"

[[steps]]
id = "crea"
kind = "api"
method = "PUT"               # GET, PUT, POST, PATCH, DELETE
path = "/api/v1/users/{{username|url}}?dry_run=1"
capture = "json"
expect = { json = { status = "created" } }

[steps.body]                 # il corpo JSON
email = "{{email}}"
profili = "{{profili|pairs:code,sections}}"
password = "{{password}}"

[api]                        # facoltativo: questi sono i valori predefiniti
base = "{{env.APP_URL}}"
token = "{{env.AUTH_PROVISIONING_API_TOKEN|or:env.AUTH_INTERNAL_API_TOKEN}}"
```

- **Segnaposto**: solo `{{nome}}` e `{{nome.campo}}` (con eventuali filtri) sono segnaposto; il resto tra graffe resta com'è, quindi `docker ps --format '{{.Names}}'` funziona. `{{nome}}` è un dato del modulo, `{{options.campo}}` un valore letto da una sorgente, `{{crea.campo}}` l'output JSON di un passo con `id`. Nei comandi ogni valore diventa **una parola sola** tra apici: non può aggiungere opzioni o comandi. `{app}` è il percorso dell'app Laravel: se la procedura lo usa e il server ne ha più di una, nel modulo compare il menu **App Laravel** (su più server insieme vale l'app di serie di ognuno).
- **Filtri**: `lower`, `upper`, `trim`, `first`, `nospace`, `ascii`, `default:X`, `join:,`, `json`, `arg:--opzione=` (l'opzione con il valore, niente se il valore è vuoto; per un sì/no l'opzione da sola), `url` (il valore dentro un indirizzo), `pairs:code,sections` (i profili scelti come elenco di oggetti, per il corpo JSON) e `or:altro.valore` (il valore di `altro.valore` quando questo manca o è vuoto, es. `{{env.A|or:env.B}}`).
- **API**: le richieste partono **dal server**, attraverso SSH: Skipper prova prima il server web del server stesso (127.0.0.1, con il nome di `APP_URL` per il certificato) e poi l'indirizzo di `APP_URL`. Se l'API risponde «troppe richieste» (429) Skipper aspetta e riprova. Il token è `AUTH_PROVISIONING_API_TOKEN` del `.env` e, con i core che non lo hanno ancora (o con il valore vuoto), `AUTH_INTERNAL_API_TOKEN`; una procedura che scrive a mano `token = "{{env.AUTH_INTERNAL_API_TOKEN}}"` riceve 401 appena sull'installazione viene impostato il token dedicato: basta togliere la riga e lasciare il valore predefinito. Nel corpo, una stringa fatta di un solo `{{…}}` mantiene il tipo del valore (sì/no, elenco) e i campi vuoti non vengono inviati. Una risposta non 2xx conta come un codice di uscita diverso da zero, ma lo `status` del JSON e `status_messages` funzionano come per i comandi.
- **Menu da un elenco**: `choice_value` sceglie il campo usato come valore (es. `codice`) e `choice_label` l'etichetta, con i campi dell'elemento (`"{{sezione}} · {{descrizione}}"`).
- **Passi**: `expect` dice cosa conta come riuscito (`exit0`, `contains`, `json`), `stop_on_fail` se fermarsi, `timeout_secs` il tempo massimo (il comando viene fermato anche sul server), `read_only = true` lo tiene fuori dal registro produzione, `status_messages` traduce lo `status` del JSON in un messaggio chiaro.
- **Segreti**: un parametro `type = "password"` (con `[params.generate]` per generarlo; scritto a mano rispetta `max` e `pattern`, es. `pattern = "[0-9]{6,}"` per un PIN) e i valori riservati del `.env` (token, password, chiavi) possono stare solo in `stdin`, nel corpo di un passo `api` e nel messaggio; Skipper rifiuta il file se compaiono in un comando o in un indirizzo, e li nasconde ovunque (output, storico, rapporto, registro produzione).
- **Formato**: `format = 2` serve per `env` e `api`, `format = 3` per i passi `always`; una versione di Skipper più vecchia rifiuta questi file chiedendo di aggiornarsi.

### Passi sempre eseguiti

Un passo con `always = true` (`format = 3`) gira anche quando la procedura si è fermata prima: dopo un passo fallito, una conferma annullata o **Ferma**. Serve per rimettere le cose come stavano, per esempio riaccendere i container spenti per liberare una porta:

```toml
format = 3

[[steps]]
title = "Ripristina i container"
command = "test -f ~/.cache/stato && xargs -r docker start < ~/.cache/stato; rm -f ~/.cache/stato"
always = true
stop_on_fail = false
```

- I passi normali dopo l'interruzione restano **saltati**; quelli `always` partono nell'ordine in cui sono scritti. Nell'elenco dei passi, nell'anteprima e nel rapporto sono segnati **sempre**.
- **Ferma**, premuto prima o mentre il passo gira, non lo interrompe: lo ferma solo il suo `timeout_secs`, quindi tienilo breve. Un passo `sudo` può chiedere la password anche dopo Ferma.
- Il passo deve funzionare anche quando la procedura si è fermata prima di preparare qualcosa: controlla cosa c'è da disfare (un file di stato, un container acceso) invece di darlo per scontato.
- Non vale per i passi di conferma. L'esito della procedura resta quello dell'interruzione (fermata o con errori); un passo `always` fallito la segna con errori.

## Dai Runbook alle Procedure

I Runbook sono diventati Procedure. La prima volta che apri Procedure, ogni runbook salvato diventa una **bozza** con gli stessi passi (comandi e conferme, con i controlli di codice di uscita e testo), e i `{{valori}}` diventano dati del modulo. Le bozze restano su questo Mac: con **Condividi** e poi commit e push dal pannello Git le condividi con il team. Come i runbook, una procedura fatta solo di comandi e conferme si può eseguire su più server.
