# Skipper (ex Connector): regole per lo sviluppo

Architettura, convenzioni e note (decisioni, trappole note) sono in `docs/tecnico/` (`architettura.md`, `convenzioni.md`, `note.md`), mostrate anche nella Guida sotto «Come è fatto Skipper». Leggile prima di toccare un'area che non conosci e aggiornale nello stesso commit quando aggiungi un modulo, cambi un flusso o scopri una trappola.

- **Interfaccia ridimensionabile.** Ogni colonna laterale, pannello di dettaglio o divisione (lista/dettaglio, editor/risultati, barra in basso) deve essere ridimensionabile col trascinamento e ricordare la misura: usa `usePaneSize` (`src/lib/colwidths.tsx`). Per le larghezze usa `axis: "x"`, per le altezze `axis: "y"`, e `edge: "start"` quando la maniglia sta a sinistra o in alto. Il pannello va reso `relative` e la misura passata come `style`, non come classe fissa (`w-72`, `h-1/2`…).
- **Campi di testo.** Le maiuscole automatiche e la correzione di macOS sono disattivate per tutti i campi da `src/lib/inputs.ts`: non servono attributi nei nuovi campi.
- **Formattazione.** Non lanciare prettier su file interi: il progetto non ha una configurazione e il codice usa righe lunghe. Modifica solo le righe toccate.
- **Lingua.** Tutta l'interfaccia, il manuale (`docs/manuale`) e il CHANGELOG sono in italiano. Ogni funzione nuova va nel manuale e nel CHANGELOG (`pnpm docs:check`).
- **Rust.** Compila sempre con il limite di memoria:
  `systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 -p CPUQuota=150% -- nice -n 19 env CARGO_BUILD_JOBS=1 ~/.cargo/bin/cargo …`
