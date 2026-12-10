# Manuale utente

Il manuale è scritto in Markdown in `docs/manuale/`: si legge sul sito del repository (GitLab, GitHub) ed è incluso nell'app, che lo mostra nel pannello **Guida** (<kbd>F1</kbd>).

## Struttura

- Un file per capitolo, con un prefisso numerico per l'ordine: `03-dati.md`. L'identificativo del capitolo è il nome senza numero e senza estensione (`dati`).
- Il titolo del capitolo è il primo `# `. I `## ` sono le sezioni dell'indice. L'ancora di una sezione è il titolo in minuscolo, senza accenti, con i trattini (`## Copiare dati tra connessioni` → `copiare-dati-tra-connessioni`).
- Immagini in `docs/manuale/img/`, richiamate con `![didascalia](img/nome.jpg)`.
- Link tra capitoli con il nome del file: `[Utenti](07-utenti.md#creare-un-utente)`. Funzionano sia sul sito del repository sia nell'app.
- Sono supportati titoli, paragrafi, elenchi (un livello di annidamento), tabelle, codice, immagini, link, `<kbd>` e gli avvisi `> [!NOTE]`, `> [!TIP]`, `> [!WARNING]`.

Il caricamento avviene in `src/features/help/manual.ts` (`import.meta.glob` dei `.md` e delle immagini); il renderer è `src/features/help/Markdown.tsx`, che costruisce elementi React senza HTML grezzo.

## Aiuto contestuale

- `openHelp("capitolo#sezione")` (`src/lib/help.ts`) apre la guida in un punto preciso.
- `<HelpButton topic="…" />` è il piccolo **?** da mettere nelle schermate.
- `<Modal help="…">` aggiunge il **?** nel titolo di una finestra (chiude la finestra e apre la guida).
- Le barre degli strumenti SQL e Redis scelgono l'argomento in base alla scheda attiva (`helpTopic` in `SqlWorkspace.tsx`, mappa in `RedisWorkspace.tsx`).

## Verifiche

```bash
pnpm docs:check
```

Controlla che i link interni, le immagini e tutti gli argomenti usati nell'app (`topic="…"`, `help="…"`, `helpTopic`) puntino a capitoli e sezioni esistenti. Va eseguito quando si rinomina una sezione.

## Screenshot

```bash
pnpm exec playwright install chromium   # solo la prima volta
pnpm docs:screenshots                   # tutti
pnpm docs:screenshots dump utenti       # solo alcuni
```

Lo script `scripts/manual/screenshots.mjs` avvia Vite sulla porta 1430, apre l'app in Chromium con `scripts/manual/mock.js` al posto del backend Tauri e salva le immagini in `docs/manuale/img/` (JPEG, 1440×880, tema scuro).

- Il mock contiene **solo dati inventati** (connessioni «Demo», nomi e valori di fantasia): non usare mai dati di clienti.
- Ogni screenshot è una breve sequenza di clic. Se l'interfaccia cambia e uno screenshot fallisce, lo script lo segnala con ✗ e il nome: aggiorna i passaggi o il mock.
- Se una nuova schermata usa un comando che il mock non conosce, aggiungi il `case` corrispondente in `mock.js` (risposta `null` per default).
