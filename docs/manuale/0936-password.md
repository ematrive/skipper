# Password

**Password** tiene in Skipper le credenziali che usi tutti i giorni: gli accessi ai siti delle [pagine web](0935-pagine-web.md), che Skipper compila per te, e qualsiasi altra password (pannelli dei clienti, VPN, portali, PIN). È come il gestore di password di Chrome, protetto da **Touch ID**.

Si apre dalla barra laterale (**Password**, sotto Dashboard), da ⌘K (**Password**, oppure scrivi il nome di una voce) o dalla chiave 🔑 di una pagina web.

## Le voci

A sinistra c'è l'elenco, con la ricerca per nome, utente e sito; la colonna si allarga trascinandone il bordo. A destra c'è la voce scelta, che si modifica direttamente:

- **Nome**: come compare nell'elenco e in ⌘K. Se lo lasci vuoto, prende il nome del sito.
- **Sito** (facoltativo): l'indirizzo, per esempio `https://portale.cliente.it/`. Con il sito la password si usa nelle pagine web di quel sito; senza è una voce libera (VPN ufficio, PIN della SIM…).
- **Utente**, con il pulsante per copiarlo.
- **Password**: resta nascosta. **Mostra** la fa vedere insieme alle note, il pulsante **Copia** la copia negli appunti e il dado ne **genera** una nuova di 20 caratteri (lettere, numeri e simboli, senza caratteri che si confondono come `l` e `1`).
- **Note**: cifrate come la password e nascoste finché non premi **Mostra**. Vanno bene per PIN, domande di sicurezza, codici di recupero.

**Salva** registra le modifiche; finché non tocchi la password o le note, restano quelle di prima. **Nuova** apre una voce vuota, **Elimina** la cancella. Il doppio clic su una voce dell'elenco copia la password.

Da ⌘K, scrivendo il nome di una voce, trovi anche **Copia la password di …**, senza aprire la vista.

## Sblocco con Touch ID

Mostrare, copiare o compilare una password chiede **Touch ID**, o la password del Mac se Touch ID non c'è. Dopo, per qualche minuto (5 di solito, si cambia in [Impostazioni](14-impostazioni.md#password)), le password restano **sbloccate** e non viene chiesto di nuovo: in alto nella vista compare **Blocca**, per richiuderle subito.

- Si richiudono da sole allo scadere del tempo e quando blocchi lo schermo del Mac.
- Annullare Touch ID annulla l'azione.
- Una password copiata viene tolta dagli appunti dopo **30 secondi**, se nel frattempo non hai copiato altro.

Vedere l'elenco, i nomi e gli utenti non chiede Touch ID; le password e le note sì.

## Nelle pagine web

### Salvare una password

Quando accedi a un sito in una [pagina web](0935-pagine-web.md), sotto la barra della pagina compare **Salvare la password per *sito* (*utente*)?**:

- **Salva** la aggiunge alle password;
- **Non ora** la lascia perdere, la prossima volta te lo richiede;
- **Mai per questo sito** non te lo chiede più per quel sito (si annulla in [Impostazioni](14-impostazioni.md#password)).

Se hai già una password per quel sito e quell'utente e ne usi una diversa, compare **Aggiornare la password salvata?**. Se la password è quella già salvata, non compare nulla.

Funziona anche con gli accessi in due passaggi, come quello di Google (prima l'utente, poi la password in una seconda schermata): l'utente viene ricordato dal primo passaggio.

Se il sito apre l'accesso in una finestrella (per esempio **Continua con Google**), le password si scelgono dalla chiave **🔑** nella barra della pagina che l'ha aperta: Skipper compila la finestrella e la riporta davanti. Anche **Salvare la password?** compare in quella barra.

### Accedere con una password salvata

Quando la pagina mostra un modulo di accesso e hai password per quel sito, la chiave 🔑 nella barra della pagina diventa **blu**. Cliccala e scegli **Accedi come *utente***: dopo Touch ID Skipper compila utente e password nella pagina. Premi tu il pulsante di accesso del sito.

Negli accessi in due passaggi, dopo aver scelto l'utente nella prima schermata, la password viene compilata da sola nella seconda, se sei ancora entro i due minuti e le password sono sbloccate.

Dalla stessa chiave: **Nuova password per questo sito…** apre una voce nuova già legata al sito, e **Gestisci le password…** apre la vista.

Skipper compila solo nel sito della password: se nel frattempo la pagina è andata su un altro sito, non compila nulla. Le password di `mail.google.com` valgono anche per `accounts.google.com`, perché sono lo stesso sito.

## Importare da Chrome, Safari o Firefox

**Importa CSV** legge il file esportato da un browser:

- **Chrome**: `chrome://password-manager/settings` → **Esporta password**;
- **Safari**: menu **File → Esporta → Password**;
- **Firefox**: **Password** → **⋯** → **Esporta password**.

Le voci già presenti (stesso sito e stesso utente) non vengono duplicate: se la password è la stessa la voce viene saltata, se è diversa viene aggiornata. Alla fine un avviso dice quante voci sono state aggiunte, aggiornate e saltate.

> [!WARNING]
> Il file CSV contiene tutte le password **in chiaro**. Dopo l'importazione eliminalo e svuota il Cestino.

## Dove stanno

- Password e note stanno nella **cassaforte cifrata** di Skipper, la stessa delle password dei server (vedi [Password e segreti](12-sicurezza.md#password-e-segreti)). Nome, sito e utente stanno nel database di Skipper, per mostrare l'elenco senza Touch ID.
- Restano **solo su questo Mac**: non vanno nell'[archivio del team](021-team.md) e non sono mai date all'Assistente né agli agenti.
- La password presa da una pagina web non passa dall'interfaccia: resta dentro Skipper finché non premi **Salva**, poi va nella cassaforte.

## Cosa non fa

- Non compila i moduli di accesso **dentro un riquadro** (iframe) della pagina: in quel caso copia la password dalla vista e incollala.
- Non gestisce le **passkey** e i **codici a due fattori** (OTP): un codice di recupero può stare nelle note.
- Non sincronizza le password tra più Mac. Per spostarle su un nuovo Mac usa [Backup e migrazione](14-impostazioni.md#backup-e-migrazione), che le porta insieme a tutto il resto; oppure esportale dal browser e importale anche lì.
- Non compila nel browser (Chrome, Safari): solo nelle pagine web di Skipper.
