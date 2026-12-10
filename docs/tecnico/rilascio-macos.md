# Rilascio per macOS

Le versioni pubblicate le costruisce la CI di GitHub (`.github/workflows/release.yml`) al push di un tag `vX.Y.Z`. Ne esce un'app **universale** (Apple Silicon + Intel) in un `.dmg`, firmata con il certificato del progetto, più l'aggiornamento firmato che le app installate scaricano da sole. `pnpm release:mac` (`scripts/release-mac.sh`) fa la stessa build sul Mac, per provarla in locale.

## Creare una versione

1. Prepara il rilascio come in [Sviluppo → Rilasciare una versione](sviluppo.md#rilasciare-una-versione): CHANGELOG, versione nei tre file, commit e tag `vX.Y.Z`, push del commit e del tag.
2. Il workflow **Rilascio**:
   1. controlla che il tag corrisponda alla versione di `package.json`;
   2. prende le note dal CHANGELOG (`scripts/changelog-section.mjs`);
   3. importa il certificato self-signed in un portachiavi suo e lo rende attendibile per la firma del codice. Non lo passa a `tauri-action` come `APPLE_CERTIFICATE`, perché in quel caso Tauri cerca solo identità Apple (Developer ID…) e non trova un certificato self-signed; gli passa solo il nome (`APPLE_SIGNING_IDENTITY`);
   4. esegue `tauri-action` con `--target universal-apple-darwin`: build, firma dell'app, firma dell'aggiornamento, release GitHub con `.dmg`, `.app.tar.gz`, `.sig` e `latest.json`;
   5. verifica che l'eseguibile contenga arm64 e x86_64 e che la firma sia quella del certificato, non ad-hoc.
3. Il job usa l'ambiente **release** e si ferma in attesa (**Waiting**): parte solo dopo **Review deployments → Approve** del manutentore, dal sito o dall'app mobile di GitHub.
4. Per una prova senza annunciarla alle app: **Actions → Rilascio → Run workflow** con un tag come `v1.47.0-rc.1`. Crea una release **bozza**, che `releases/latest/download/latest.json` non vede.

### Secrets e protezioni del repository

I secrets di firma stanno nell'**ambiente `release`** (**Settings → Environments → release**), non tra quelli del repository. Così li vede solo il job di rilascio, dopo l'approvazione. L'ambiente:
- ha come revisore obbligatorio il manutentore;
- accetta solo i tag `v*` e il branch `main` (per le prove con **Run workflow**).

Per impostarli: `gh secret set NOME --env release -R ematrive/skipper`.

Due ruleset proteggono il resto:
- i tag `v*` non si cancellano né si spostano, e li crea solo l'amministratore;
- `main` non si cancella e non accetta force push.

Secrets dell'ambiente `release`:

| Secret | Cosa |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | chiave privata che firma gli aggiornamenti (`pnpm tauri signer generate`); la pubblica è in `plugins.updater.pubkey` di `tauri.conf.json` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | la sua password (vuota se la chiave non ne ha) |
| `APPLE_CERTIFICATE` | il certificato di firma con la chiave privata, `.p12` in base64 (`base64 -i Skipper.p12`) |
| `APPLE_CERTIFICATE_PASSWORD` | la password del `.p12` |
| `APPLE_SIGNING_IDENTITY` | il nome del certificato, per esempio `Skipper Firma` |
| `CONNECTOR_GOOGLE_CLIENT_ID`, `CONNECTOR_GOOGLE_CLIENT_SECRET` | facoltativi: il client Google incluso nell'app (vedi sotto) |

La chiave degli aggiornamenti e il `.p12` vanno conservati anche fuori da GitHub, per esempio in un gestore di password. Perdendo la chiave, le app installate non accettano più aggiornamenti e vanno reinstallate a mano. Con un certificato nuovo macOS tratta Skipper come un'altra app e chiede di nuovo l'accesso alla cassaforte.

## Build sul Mac

```bash
xcode-select --install                    # strumenti di compilazione Apple
brew install node pnpm rustup gh          # se mancano
rustup-init -y                            # se Rust non è installato
rustup target add aarch64-apple-darwin x86_64-apple-darwin
pnpm release:mac                          # ALLOW_UNTAGGED=1 ALLOW_DIRTY=1 per una prova
```

Lo script:

1. controlla che il commit sia pulito e abbia il tag della versione. `ALLOW_UNTAGGED=1` permette una build di prova, `ALLOW_DIRTY=1` ignora le modifiche locali;
2. esegue `pnpm install --frozen-lockfile` e `pnpm docs:check`;
3. esegue `pnpm tauri build --target universal-apple-darwin`, firmando con il certificato di `.env.apple`;
4. verifica che l'eseguibile contenga arm64 e x86_64, la firma (`codesign`), Gatekeeper (`spctl`, solo se firmata) e l'integrità del `.dmg`;
5. copia il risultato in `release/Skipper-X.Y.Z-macOS.dmg` con il suo `.sha256`. La cartella `release/` è ignorata da git;
6. con `--team` lo pubblica nell'**archivio del team** con `scripts/publish-team.sh` (vedi sotto).

## Firma e notarizzazione

### Senza account Apple (firma ad-hoc)

Se non c'è `.env.apple` lo script firma l'app **ad-hoc** (`APPLE_SIGNING_IDENTITY=-`). L'app funziona, ma Gatekeeper la blocca al primo avvio sui Mac dei colleghi, che devono sbloccarla una volta: vedi il capitolo del manuale [Installare Skipper](../manuale/015-installazione.md#il-primo-avvio).

C'è anche un effetto sul Portachiavi e sulle cartelle protette: la firma ad-hoc identifica la singola build (il suo hash), quindi dopo ogni aggiornamento macOS tratta Skipper come un'app nuova. Chiede di nuovo l'accesso alla chiave della cassaforte e anche a **Documenti, Scrivania, Download** e ai volumi esterni, appena il terminale o i file di Questo Mac ci entrano. I programmi lanciati dal terminale di Questo Mac (shell, git, Claude Code) chiedono a nome di Skipper.

### Con un certificato self-signed (gratis): per le cartelle, non per il Portachiavi

**Le cartelle (Documenti, Scrivania, Download…)** sono un'altra cosa rispetto al Portachiavi: i permessi della Privacy (TCC) vengono confrontati con il requisito designato dell'app. Con lo stesso certificato self-signed quel requisito resta identico tra le versioni (`identifier "it.sintattica.connector" and certificate leaf = H"…"`), quindi il permesso dato una volta dovrebbe valere anche per le versioni successive. È lo stesso motivo per cui strumenti come yabai consigliano un certificato self-signed per non ridare i permessi a ogni build. **Da verificare** con la prova del punto 5, guardando anche le cartelle e non solo il Portachiavi. Il Portachiavi invece continua a chiedere una volta per aggiornamento (vedi sotto), come con la firma ad-hoc: con il certificato non si perde niente.


Provato il 10/11/2026: firmando due build con lo stesso certificato self-signed il requisito designato è identico (`certificate leaf = H"…"`), ma `TeamIdentifier=not set` e macOS ha chiesto di nuovo **tutte** le password. Senza Team ID il Portachiavi lega «Consenti sempre» alla singola build. Per questo Skipper tiene i segreti nella cassaforte (`src-tauri/src/vault.rs`): una sola voce nel Portachiavi, quindi una richiesta per aggiornamento. Il certificato self-signed resta facoltativo; a zero richieste si arriva solo con un Team ID (Developer ID, sotto). I passi qui sotto servono solo se si vuole riprovare.

#### Passi

Senza account Apple si può firmare sempre con lo **stesso certificato**, sperando che macOS riconosca le versioni successive come la stessa app e mantenga il «Consenti sempre» del Portachiavi. **Non è garantito**: oltre al requisito designato, il Portachiavi può legare l'accesso al Team ID (che un certificato self-signed non ha) e allora ripiega sull'impronta della singola build. Va quindi **provato** (punto 5) prima di contarci. Gatekeeper sui Mac dei colleghi chiede comunque lo sblocco al primo avvio (l'app non è notarizzata).

1. Sul Mac che fa le release: **Accesso Portachiavi** → menu Accesso Portachiavi → **Assistente Certificato** → **Crea un certificato…**
   - Nome: per esempio `Skipper Firma`;
   - Tipo di identità: **Radice autofirmata**;
   - Tipo di certificato: **Firma del codice**.
2. Nel Portachiavi apri il certificato → **Attendibilità** → «Firma del codice»: **Fidati sempre**. Verifica che compaia:

   ```bash
   security find-identity -v -p codesigning
   ```

3. Crea `.env.apple` con la sola riga:

   ```bash
   APPLE_SIGNING_IDENTITY="Skipper Firma"
   ```

4. **Esporta** il certificato con la chiave privata (.p12, con una password) e conservalo in un posto sicuro (per esempio un gestore di password): un certificato nuovo, anche con lo stesso nome, è per macOS un'altra app e il Portachiavi richiederebbe di nuovo l'accesso a ogni password. Lo stesso `.p12` va nei secrets di GitHub (`APPLE_CERTIFICATE`, vedi [Secrets del repository](#secrets-e-protezioni-del-repository)), così le release della CI hanno la stessa firma delle build fatte sul Mac.
5. **Prova**, prima della prima release firmata:
   - fai una build di prova (`ALLOW_UNTAGGED=1 ALLOW_DIRTY=1 pnpm release:mac`), installala, aprila e premi **Consenti sempre** a ogni richiesta del Portachiavi;
   - cambia qualcosa (anche solo una riga di commento), fai una seconda build e installala sopra la prima;
   - il risultato che decide è uno solo: **la seconda build non deve chiedere nulla** al Portachiavi. Il requisito designato uguale tra le due (`codesign -d -r- …/Skipper.app`) da solo non basta;
   - annota anche cosa dice `codesign -dv …/Skipper.app` alla riga `TeamIdentifier` (con un certificato self-signed di solito è «not set»).
   - **cartelle**: nella prima build apri nel terminale di Questo Mac `ls ~/Documents ~/Desktop` e consenti; nella seconda rifai lo stesso: con il certificato non deve chiedere niente.

   Se la seconda build chiede di nuovo, il certificato self-signed non basta. Prova un certificato **Apple Development** gratuito (Xcode → Settings → Accounts con un Apple ID personale: ha un Team ID, ma vale solo per i Mac di sviluppo). Se non basta neanche quello, la strada è raccogliere tutte le password in un solo elemento del Portachiavi, così da avere una sola richiesta per aggiornamento invece di una per password. Per ora non c'è.

Se la prova riesce, al passaggio da ad-hoc al certificato macOS chiede un'ultima volta l'accesso a ogni password salvata (premi **Consenti sempre**), poi più nulla. Lo script si ferma se il certificato indicato non è tra le identità di firma valide.

Il codice macOS (`#[cfg(target_os = "macos")]`) si può controllare anche da Linux con `dev/tools/mac-check.sh` (`cargo check` per `aarch64-apple-darwin` con un finto compilatore C: non linka).

### Con l'Apple Developer Program (consigliato)

1. Iscriviti all'[Apple Developer Program](https://developer.apple.com/programs/), come persona o come **organizzazione** (a pagamento, annuale; per un'organizzazione Apple chiede il numero D-U-N-S).
2. Crea il certificato **Developer ID Application**:
   - Xcode → Settings → Accounts → Manage Certificates → «+» → Developer ID Application;
   - oppure dal portale developer.apple.com → Certificates.

   Il certificato finisce nel Portachiavi. Verifica con:

   ```bash
   security find-identity -v -p codesigning
   ```

3. Crea una **password specifica per app** su [account.apple.com](https://account.apple.com) (Accesso e sicurezza → Password per le app) per l'Apple ID dell'account sviluppatore.
4. Copia `.env.apple.example` in `.env.apple` (ignorato da git) e compila:
   - `APPLE_SIGNING_IDENTITY` (il nome completo del certificato);
   - `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`.

   In alternativa ai tre valori dell'Apple ID si può usare una chiave API di App Store Connect: `APPLE_API_ISSUER`, `APPLE_API_KEY` e `APPLE_API_KEY_PATH`.
5. `pnpm release:mac`: Tauri firma con il certificato, abilita l'hardened runtime (`bundle.macOS.hardenedRuntime`), invia l'app ad Apple per la notarizzazione (qualche minuto) e applica il ticket. Lo script verifica con `spctl` che Gatekeeper la accetti.

Un'app firmata e notarizzata si apre con un doppio clic su qualsiasi Mac, e l'accesso al Portachiavi resta autorizzato tra una versione e l'altra.

## Client Google («Da Gmail…»)

ID e secret del client OAuth «App desktop» del progetto Google Cloud della tua organizzazione entrano nell'app al momento della build (`option_env!` in `src-tauri/src/google.rs`), ma restano fuori dal repo: copia `.env.google.example` in `.env.google` (ignorato da git) e compila `CONNECTOR_GOOGLE_CLIENT_ID` e `CONNECTOR_GOOGLE_CLIENT_SECRET`. `release-mac.sh` lo carica se c'è; senza, l'app funziona lo stesso e il client si inserisce in Impostazioni → Google. Il secret di un client desktop si può comunque estrarre dall'app: la protezione vera è la schermata di consenso **Interno** (solo gli account del tuo dominio Google Workspace). Se trapela, rigeneralo nella Console e aggiorna `.env.google`. Come creare il client: manuale, [Da Gmail](../manuale/103-agenti.md#da-gmail).

## Configurazione del pacchetto

È in `src-tauri/tauri.conf.json`, sezione `bundle`:

- **icone**: generate da `src-tauri/icons/icon.svg` con `pnpm icons`;
- **identificativo**: `it.sintattica.connector`, che non va cambiato perché da lui dipendono la cartella dei dati e le voci del Portachiavi;
- **macOS minimo**: 11.0;
- **finestra del `.dmg`**: app a sinistra, collegamento ad Applicazioni a destra.

L'app aperta dal Finder riceve il `PATH` minimo di launchd. Per dump e ripristino delle connessioni senza SSH, `local_exec_stream` (`src-tauri/src/ssh/mod.rs`) aggiunge le cartelle di Homebrew (anche i pacchetti keg-only `mysql-client`, `libpq`, `postgresql@N`), Postgres.app, MySQL ufficiale, Docker Desktop e OrbStack.

## Aggiornamenti

Dalla 1.47 l'app si aggiorna con `tauri-plugin-updater` (`src/features/update/update.ts`). All'avvio e poi al massimo una volta all'ora legge `https://github.com/ematrive/skipper/releases/latest/download/latest.json`; serve quindi un repository pubblico. **Aggiorna e riavvia** scarica l'`.app.tar.gz`, ne verifica la firma con la chiave pubblica di `plugins.updater.pubkey`, sostituisce l'app e la riavvia (`tauri-plugin-process`). Un file con una firma diversa viene rifiutato. Le note mostrate sono quelle della release, cioè la sezione del CHANGELOG.

### Il passaggio dall'archivio del team

Fino alla 1.46 l'app cercava gli aggiornamenti nell'archivio del team, il server SSH condiviso (qui con la cartella d'esempio `~/skipper-shared`):

```
~/skipper-shared/releases/
  latest.json                    versione, file, sha256, dimensione, note
  Skipper-1.46.0-macOS.dmg       gli ultimi 3 .dmg
```

Per portare quelle app alla 1.47 basta pubblicarla lì una volta, dopo la release su GitHub:

```bash
scripts/publish-team.sh v1.47.0
```

Lo script scarica il `.dmg` della release con `gh`, lo rinomina `Skipper-X.Y.Z-macOS.dmg` (le vecchie app accettano solo quel nome) e lo carica insieme a `latest.json` (`scripts/release-manifest.mjs`: le note delle ultime 15 versioni). Prima carica il `.dmg` con un nome temporaneo e `mv`, poi il manifest, e tiene solo gli ultimi 3 `.dmg`. Server e cartella non hanno valori predefiniti: vanno in `SKIPPER_RELEASE_HOST` (destinazione SSH, es. `deploy@team-server`) e `SKIPPER_RELEASE_DIR` (cartella relativa alla home remota, es. `skipper-shared`), nell'ambiente o in `.env.apple` (vedi `.env.apple.example`). Le vecchie `CONNECTOR_TEAM_SSH` e `CONNECTOR_TEAM_DIR` valgono ancora se le nuove non ci sono.

Il `.dmg` è firmato con lo stesso certificato delle versioni precedenti, quindi la cassaforte chiede l'accesso una sola volta, come per ogni aggiornamento.
