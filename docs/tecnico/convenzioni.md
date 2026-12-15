# Convenzioni

Come è organizzato il codice e quali regole seguire quando si aggiunge qualcosa. Il quadro generale dei moduli è in [Architettura](architettura.md); le decisioni e le trappole note in [Note](note.md).

## Nomi e lingua

- Il nome visibile è **Skipper** (`productName` in `src-tauri/tauri.conf.json`). Gli identificatori interni restano **connector**: `identifier` `it.sintattica.connector`, crate `connector` / `connector_lib`, database `connector.db`, chiavi di localStorage ed eventi `connector:*`. Non vanno rinominati (i nomi nuovi che si vedono fuori dall'app, come sessioni tmux e file temporanei sui server, usano invece `skipper-`): identificano dati e riferimenti esterni già sui Mac degli utenti (vedi [Note](note.md#decisioni)).
- Interfaccia, manuale (`docs/manuale`), CHANGELOG e documentazione tecnica sono in italiano. I commenti nel codice sono in inglese.
- Ogni funzione nuova va nel manuale e nel CHANGELOG (sezione «Non rilasciato»); `pnpm docs:check` controlla link, ancore e argomenti dell'aiuto.
- Non si lancia prettier su file interi: il progetto non ha una configurazione e usa righe lunghe. Si formattano solo le righe toccate.

## Struttura delle cartelle

| Dove | Cosa ci va |
|---|---|
| `src/features/<area>/` | Una cartella per area dell'interfaccia (sql, redis, servers, boards, mcp…): viste, pannelli, finestre e, se servono, il loro `*Api.ts` |
| `src/lib/` | Componenti e funzioni condivisi (dialoghi, menu, misure dei pannelli, impostazioni, navigazione). I moduli **puri** (senza import di runtime) sono quelli provati da `scripts/tests` |
| `src-tauri/src/*.rs` | Un modulo per responsabilità; le aree grandi sono cartelle (`drivers/`, `sinlog/`, `files/`, `mcp/`, `api/`, `team/`, `procedures/`, `worklog/`) |
| `src-tauri/src/commands.rs` | I `#[tauri::command]`, registrati in `generate_handler!` di `lib.rs` |
| `docs/manuale`, `docs/novita`, `docs/guide`, `docs/tecnico` | Manuale, tutorial delle versioni, guide passo passo, documentazione tecnica |
| `scripts/tests`, `scripts/manual` | Test del frontend e strumenti del manuale (controllo, screenshot, backend finto) |

## Frontend e backend

- **Nessuna rete dal frontend.** Tutto passa per i comandi Tauri (`invoke`). Il backend apre connessioni, legge segreti e applica i controlli di sicurezza; il frontend non vede mai una password salvata.
- **Wrapper tipizzati.** Ogni comando ha il suo wrapper in un oggetto letterale: `nome: (args) => invoke<T>("comando_snake", { argsCamel })`. I principali sono in `src/lib/api.ts` (`api`, `sqlApi`, `redisApi`, `toolsApi`, `sinlogApi`…), gli altri accanto alla funzione (`features/git/gitApi.ts`, `procedures/procApi.ts`, `files/fsApi.ts`, `terminal/termApi.ts`, `lib/window.ts`…), con un commento che cita il modulo Rust.
- **Comandi registrati.** `scripts/tests/commands.test.ts` controlla che ogni `invoke("x")` e `startJob("x")` di `src/` sia in `generate_handler![…]`.
- **Operazioni lunghe.** I comandi `*_start` ricevono `jobId` e `Channel<JobEvent>` e girano con `spawn_job` (annullabili con `job_cancel`); lato interfaccia `startJob` di `lib/jobs.ts` li mostra nel pannello delle attività. Flussi continui (MONITOR, Pub/Sub, log, terminali) usano canali dedicati.
- **Errori.** Il backend restituisce `AppError` con un `kind` (`hostKeyUnknown`, `hostKeyChanged`, `other`); per le chiavi host il frontend usa `withHostKeyPrompt`.
- **Azioni tipizzate, mai stringhe di comando dal frontend.** Le operazioni che diventano comandi shell o SQL arrivano come enum o strutture (`GitAction`, `UserOp`, operazioni DDL) e il backend costruisce il comando: nomi validati, `--` prima dei percorsi, argomenti quotati.

## Segreti

- I segreti stanno in `vault.rs` (file cifrato AES-256-GCM, chiave nel Portachiavi) e si leggono con `secrets.rs` per account (`{id}:db`, `{id}:ssh`, `{id}:sudo`…). Nello store SQLite e nei JSON delle configurazioni **non ci sono segreti**.
- `SecretsInput`: `None` = mantieni il valore salvato, `""` = rimuovilo.
- Nei testi salvati (cronologia, errori, risposte mostrate all'Assistente) le credenziali si mascherano: `redact.rs` per l'SQL, `mcp/mask.rs` per quello che vedono gli agenti.
- Nei campi password dell'interfaccia si usa `SecretInput` (con l'occhio per mostrare il testo).
- Le regole complete sono in [Sicurezza](sicurezza.md).

## Interfaccia

### Viste e strumenti

- Le viste pesanti si registrano in `src/features/views.ts` con `lazyView(() => import(…))` e si importano solo da lì, così il bundle iniziale resta piccolo.
- Uno strumento nuovo tocca più punti, da tenere allineati:
  - l'unione `Tool` (`App.tsx`, `onTool` in `Sidebar.tsx`, `PaletteActions.tool` in `CommandPalette.tsx`, `openTool` in `lib/nav.ts`);
  - `TOOL_INFO` in `Sidebar.tsx` e `DEFAULT_LAYOUT` in `lib/sidebarLayout.ts` (barra laterale);
  - `SPLIT_TOOLS` in `lib/toolPanes.ts`, lo `switch` di `toolView` in `App.tsx` e `paneLabel` in `lib/rightTabs.ts` se è affiancabile (la palette aggiunge da sola «Affianca X»); uno strumento che si accende nelle Impostazioni va escluso in `splitTools` quando è spento;
  - `ALL_TOOLS` in `lib/toolOrder.tsx` se è una scheda di server o di Questo Mac.
- Per aprire una vista caricata in lazy dall'esterno si usa «richiesta in sospeso + `CustomEvent` + take» (`settingsNav.ts`, `mcpSaved.ts`), con eventi `connector:*`.
- Le viste nascoste restano montate: timer e aggiornamenti automatici si fermano con `useActive()` (`lib/active.tsx`).

### Pannelli ridimensionabili

Ogni colonna laterale, pannello di dettaglio o divisione si ridimensiona col trascinamento e ricorda la misura:

```tsx
const { size, handle } = usePaneSize("boards:chat", { axis: "x", edge: "start", def: 380, min: 260, max: 700 });
<aside className="relative" style={{ width: size }}>{handle}…</aside>
```

`axis: "x"` per le larghezze, `"y"` per le altezze, `edge: "start"` quando la maniglia sta a sinistra o in alto. Il pannello è `relative` e la misura va in `style`, mai come classe fissa (`w-72`, `h-1/2`). Per le colonne delle tabelle: `useTableColumns` / `useColumnWidths` con `ResizeHandle`; per le griglie divisibili `useSplitGrid` (`lib/splitGrid.tsx`).

### Dialoghi, conferme e produzione

- `confirmDialog` e `formDialog` (`lib/dialog.tsx`) restituiscono promise e sono montati da `DialogHost`; mai `window.confirm/prompt/alert`. Per le finestre complesse `<Modal title footer wide help="capitolo#sezione">`.
- Le operazioni su una risorsa di **produzione** chiedono conferma con `confirmProd` o `confirmTyped` (`lib/prodConfirm.ts`), che fissano *come* chiedere; *quando* chiedere lo decide la schermata. Per l'SQL `dangerous(sql, kind)` (`lib/dangerous.ts`) trova la prima istruzione rischiosa. Le regole per l'utente sono nel capitolo [Sicurezza del manuale](../manuale/12-sicurezza.md).

### Menu, campi e tasto destro

- Menu contestuali con `ContextMenu` (`lib/ContextMenu.tsx`): stato locale `menu`, `onContextMenu` con `preventDefault` e `<ContextMenu {...menu} onClose=…/>`. Il menu di WebKit non compare mai: `lib/rightclick.tsx` offre Taglia/Copia/Incolla nei campi e Copia sul testo selezionato (`data-native-menu` per escludere un elemento).
- Maiuscole automatiche e correzione di macOS sono tolte da tutti i campi da `lib/inputs.ts`: i campi nuovi non hanno bisogno di attributi (`data-autocorrect` per riattivarle in un campo).
- I link esterni si aprono nel browser (`lib/links.ts`).

### Aiuto contestuale

`openHelp("capitolo#sezione")`, `<HelpButton topic="…"/>` e `<Modal help="…">` portano al punto giusto del manuale; `pnpm docs:check` verifica che ogni argomento esista. Dettagli in [Manuale utente](manuale.md).

### Aspetto

- Tailwind v4, tema chiaro/scuro con la classe `.dark` su `<html>` (`lib/theme.ts`, variante in `src/index.css`).
- L'accento è `sky`: le Impostazioni ne riscrivono le variabili `--color-sky-*` con le tinte di `lib/accents.ts`, quindi nel codice si usa sempre `sky-*`. Verde, ambra e rosso sono riservati agli stati (ok, attenzione, problemi).
- Icone solo da `lucide-react`, di solito `size-4`.

## Stato e persistenza

| Cosa | Dove |
|---|---|
| Dati e impostazioni del backend (server, query, note, dashboard, impostazioni di brave/procedure/ore…) | SQLite di `store.rs`, via `invoke` |
| Impostazioni dell'interfaccia | `connector:settings` in localStorage (`lib/settings.ts`, `useSettings`/`setSetting`, con `DEFAULTS`: i campi nuovi non richiedono migrazione) |
| Misure di pannelli e colonne | `lib/colwidths.tsx` |
| Piccole preferenze, tema, zoom, sessione | moduli propri in `lib/` (`prefs.ts`, `theme.ts`, `gestures.ts`, `session.ts`) |

localStorage si usa sempre «al meglio», dentro `try/catch`, con chiavi prefissate (`connector:…`). Gli store condivisi senza React usano `useSyncExternalStore` con un insieme di listener (`openstore.ts`, `boards.ts`, `theme.ts`).

Con più finestre, i lavori unici (monitor, barra dei menu, avvisi) li tiene la finestra `main` (`isMainWindow` in `lib/window.ts`); i Testi stanno in una finestra alla volta (`lib/textsOwner.ts`).

## Rust

- Compilare sempre con il limite di memoria:
  `systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0 -p CPUQuota=150% -- nice -n 19 env CARGO_BUILD_JOBS=1 ~/.cargo/bin/cargo …`
  e per test e clippy anche `CARGO_INCREMENTAL=0` (vedi [Note](note.md#trappole-note)).
- Richieste a Internet solo con il client di `http.rs` (timeout su ogni richiesta).
- Comandi sui server tramite il pool SSH (`ssh/mod.rs`), comandi locali con `localenv.rs` (PATH della shell di login).
- Operazioni sui server in sola lettura quando possibile; quello che modifica (sudo, servizi, pulizie) è esplicito, confermato e, per gli agenti, una proposta da approvare.

## Test e verifiche

| Comando | Cosa controlla |
|---|---|
| `pnpm test` | Test Node di `scripts/tests/*.test.ts` sui moduli puri, comandi registrati, soglie uguali tra `lib/thresholds.ts` e `sinlog/health.rs` |
| `pnpm test:ui` | Prova dell'interfaccia con Playwright e il backend finto `scripts/manual/mock.js` |
| `pnpm build` | `tsc` e build di Vite |
| `pnpm docs:check` | Manuale, novità, guide e pagine tecniche: link, ancore, argomenti dell'aiuto, versione uguale ovunque |
| `cargo test` | Test Rust; `CONNECTOR_IT=1` per quelli d'integrazione con l'ambiente di `dev/` |

I moduli provati da Node non devono avere import di runtime (lo dichiarano in testa). Dettagli in [Sviluppo e test](sviluppo.md).

## Documentazione

Quando si aggiunge un modulo, si cambia un flusso o si scopre una trappola, nello stesso commit si aggiornano [Architettura](architettura.md), questa pagina o [Note](note.md). Queste pagine sono anche nella Guida dell'app, sotto «Come è fatto Skipper».
