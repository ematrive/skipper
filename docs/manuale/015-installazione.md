# Installare Skipper

Skipper per macOS è distribuito come file **.dmg** nella pagina **Releases** del repository del progetto. Lo stesso file funziona sui Mac con processore Apple (M1, M2…) e Intel; serve macOS 11 Big Sur o successivo.

## Installazione

1. Scarica l'ultima versione dalla pagina [Releases](https://github.com/ematrive/skipper/releases/latest): il file `Skipper_x.y.z_universal.dmg`. Non serve un account GitHub. Nell'archivio del team il file si chiama `Skipper-x.y.z-macOS.dmg` (fino alla 1.32.1 `Connector-x.y.z-macOS.dmg`).
2. Apri il file: compare una finestra con l'icona di Skipper e la cartella Applicazioni.
3. **Trascina Skipper sulla cartella Applicazioni.**
4. Espelli il disco «Skipper» (dal Finder o dalla Scrivania) e cestina il `.dmg`.
5. Apri Skipper da Applicazioni, Launchpad o Spotlight (<kbd>⌘</kbd> <kbd>Spazio</kbd>, «Skipper»).

## Da Connector a Skipper

Dalla versione 1.27 l'app si chiama **Skipper** (prima era **Connector**). Aggiornando da una versione precedente, nella cartella Applicazioni trovi **Skipper** accanto al vecchio **Connector**: apri Skipper, controlla che ci sia tutto e cestina Connector. Connessioni, password, impostazioni, widget e regole di rete restano, perché sono salvati fuori dall'app e Skipper li ritrova. Le parti interne mantengono il vecchio nome (per esempio la cartella dei dati e le regole di rete), quindi in qualche percorso leggerai ancora «connector».

## Il primo avvio

Se la versione che hai scaricato è firmata e notarizzata da Apple, si apre subito. Altrimenti macOS la blocca al primo avvio con un messaggio come «Apple non può verificare che "Skipper" sia privo di malware» oppure «"Skipper" è danneggiata». Non è danneggiata: semplicemente non è passata dal controllo di Apple. Per sbloccarla, una volta sola:

- **macOS 15 Sequoia e successivi**: prova ad aprirla, chiudi l'avviso, poi apri **Impostazioni di Sistema → Privacy e sicurezza**, scorri fino a «"Skipper" è stata bloccata…» e premi **Apri comunque**; conferma con la password del Mac.
- **macOS 11–14**: in Applicazioni fai **clic destro** (o <kbd>Ctrl</kbd>+clic) su Skipper → **Apri** → **Apri**.
- Se compare «è danneggiata e non può essere aperta», apri il Terminale e scrivi:

```
xattr -dr com.apple.quarantine /Applications/Skipper.app
```

Dopo il primo avvio Skipper si apre normalmente. Lo sblocco vale per la copia scaricata: se scarichi a mano un altro `.dmg` va ripetuto. Gli aggiornamenti installati dall'app con **Aggiorna e riavvia** (vedi [Aggiornare](#aggiornare)) non lo chiedono, perché il file non passa dal browser.

## Permessi richiesti

- **Portachiavi**: macOS può chiedere «Skipper vuole utilizzare informazioni riservate memorizzate nel portachiavi». Inserisci la password del Mac e premi **Consenti sempre**. Le password stanno in una cassaforte cifrata con una sola chiave nel Portachiavi, quindi dopo un aggiornamento la richiesta arriva **una volta sola**. Passando da una versione precedente arriva ancora una volta per ogni password salvata: Skipper le sposta nella cassaforte, poi non servono più.
- **Touch ID**: all'avvio Skipper chiede Touch ID per aprire la finestra (si può disattivare, vedi [Touch ID](12-sicurezza.md#touch-id)).
- **Rete locale**: se macOS chiede di consentire a Skipper di trovare dispositivi sulla rete locale, consenti: serve per i database raggiungibili in rete.

## Prima di usarlo

- Se i server si raggiungono attraverso una VPN (per esempio **NetBird**), la VPN deve essere attiva.
- Per l'autenticazione SSH con **ssh-agent** la tua chiave deve essere caricata. Per caricarla una volta per tutte nel Portachiavi di macOS:

```
ssh-add --apple-use-keychain ~/.ssh/id_ed25519
```

Poi crea i server e le loro risorse come spiegato in [Server e risorse](02-connessioni.md).

## Aggiornare

Skipper controlla da solo se c'è una versione nuova: all'avvio e poi circa una volta all'ora, leggendo l'ultima release pubblicata su GitHub. Si può spegnere in [Impostazioni → Aggiornamenti](14-impostazioni.md#aggiornamenti). Quando c'è una versione nuova, in fondo alla barra laterale compare **Skipper x.y.z disponibile**. Se la finestra è chiusa o dietro altre app, arriva anche una notifica, una sola volta per versione. Con **Scarica da solo le nuove versioni** (acceso di partenza) Skipper intanto la scarica, senza installarla.

Per installare:

1. clicca l'avviso: vedi le novità della versione;
2. premi **Aggiorna e riavvia**: Skipper scarica la versione nuova, controlla che sia firmata dal progetto, sostituisce l'app e si riapre.

Un aggiornamento con una firma sbagliata viene rifiutato: Skipper installa solo le versioni firmate con la chiave del progetto.

**Più tardi** nasconde l'avviso fino al prossimo avvio. **Salta questa versione** non la annuncia più: l'avviso torna solo con la versione successiva (si annulla in Impostazioni → Aggiornamenti). Per controllare subito: **Cerca ora** in Impostazioni → Aggiornamenti, oppure <kbd>⌘</kbd> <kbd>K</kbd> → **Verifica aggiornamenti di Skipper**.

Fino alla versione 1.46 gli aggiornamenti arrivavano dall'archivio del team, con il `.dmg` da aprire e l'app da sostituire a mano: chi ha una di quelle versioni la aggiorna così un'ultima volta, alla 1.47; da lì in poi Skipper si aggiorna da solo.

Puoi anche scaricare il `.dmg` dalla pagina Releases del progetto su GitHub e sostituire l'app trascinandola in Applicazioni. Connessioni, password, cronologia e query salvate restano: sono conservati fuori dall'app. Al primo avvio della nuova versione compare l'avviso con le [novità](../../CHANGELOG.md).

## Disinstallare

Trascina Skipper dal Finder al Cestino. Le connessioni e la cronologia restano in `~/Library/Application Support/it.sintattica.connector` e le password nel Portachiavi (voci «it.sintattica.connector»): eliminale a mano se vuoi rimuovere tutto.
