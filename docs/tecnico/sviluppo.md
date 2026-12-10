# Sviluppo

## Requisiti

- Node.js e **pnpm**
- Rust stabile (rustup)
- Su macOS: Xcode Command Line Tools

```bash
pnpm install
pnpm tauri dev          # app in sviluppo (Vite su :1420 + backend Rust)
pnpm build              # solo frontend: tsc + vite build
pnpm tauri build        # pacchetto dell'app
```

## Ambiente di test

`dev/compose.yaml` (progetto `connector-dev`) riproduce un server SinLog:

| Servizio | Dettagli |
|---|---|
| `sshd` | `127.0.0.1:2222`, utente `dev`, chiave `dev/ssh/id_ed25519` |
| `mysql` | MySQL 8.4, utente `sinlog` / `sinlogpw`, seed `dev/seed/mysql.sql` |
| `postgres` | Postgres 16, stesse credenziali |
| `redis` | Redis 8, password `redispw` |

I database sono raggiungibili **solo dal container SSH** (rete `backend`), come sui server dei clienti.

```bash
dev/setup.sh                                   # genera la chiave e avvia i container
cd src-tauri && CONNECTOR_IT=1 cargo test --tests
```

Per provare l'app su questo ambiente crea una connessione con SSH `127.0.0.1:2222`, utente `dev`, chiave `dev/ssh/id_ed25519`, e come host del database `mysql`, `postgres` o `redis`.

## Test

- **Unit test**: `cd src-tauri && cargo test --lib`. Coprono la generazione di SQL, il quoting, le password mascherate, SCRAM, la ricerca e i parser.
- **Integrazione** (`src-tauri/tests/*.rs`): girano solo con `CONNECTOR_IT=1` e usano l'ambiente `dev/`. Ogni suite usa nomi dedicati (DB Redis 6–9, utenti `it_usr_*`, database `t6`/`usr_it`) e li ripulisce anche in caso di errore.
- I test che salvano nel portachiavi (es. `units::remembered_sudo_password`) si saltano da soli senza Secret Service. Su Linux senza desktop si lanciano con un portachiavi temporaneo: `XDG_DATA_HOME=$(mktemp -d) dbus-run-session -- sh -c 'printf devpw | gnome-keyring-daemon --unlock --components=secrets >/dev/null; CONNECTOR_IT=1 cargo test --test units'`.
- Il codice solo macOS (Touch ID, blocco schermo) si controlla da Linux con `dev/tools/mac-check.sh`.
- I test d'integrazione di SinLog (`phase5`, `agent`) usano PostgreSQL come SinLog v6; la parte per i clienti v5 su MySQL (code, replica, diff degli schemi) gira solo con `CONNECTOR_IT_MYSQL=1` e il MySQL di `dev/` acceso (`docker compose up -d mysql`).
- `CONNECTOR_IT_AGENT=1` abilita il test con ssh-agent (con `dev/ssh/id_ed25519` caricata).
- `keychain_roundtrip` richiede un Portachiavi o un Secret Service attivo.
- **Frontend**: `pnpm test` esegue tutti i test di `scripts/tests/*.test.ts` (logica pura, senza browser). `pnpm test:ui` apre l'interfaccia vera in Chromium con il backend finto del manuale (`scripts/manual/mock.js`), apre alcune viste, trascina il divisore della vista affiancata e fallisce se la pagina dà errori: da lanciare dopo modifiche a stato, navigazione o caricamento delle viste.
- **Lint**: `cargo clippy --all-targets` deve restare pulito; `pnpm build` esegue `tsc`.

## Rilasciare una versione

La numerazione segue il [versionamento semantico](https://semver.org/lang/it/): correzioni → `x.y.Z`, nuove funzioni → `x.Y.0`, cambi incompatibili (es. formato dei dati locali) → `X.0.0`.

1. In `CHANGELOG.md` sposta le voci da «Non rilasciato» in una nuova sezione `## [x.y.z] - AAAA-MM-GG`, in linguaggio da utente: è quello che si vede in app in **Guida → Novità**.
2. Porta la versione a `x.y.z` in `package.json`, `src-tauri/tauri.conf.json` e `src-tauri/Cargo.toml`, poi `cargo check` per aggiornare `Cargo.lock`.
3. `pnpm docs:check`: verifica che le tre versioni coincidano, che il CHANGELOG abbia la sezione e che i link del manuale siano validi.
4. Commit «Versione x.y.z», poi `git tag -a vx.y.z -m "Skipper x.y.z"`, poi `git push && git push origin vx.y.z`.
5. Il push del tag avvia la CI di GitHub (`.github/workflows/release.yml`): costruisce il `.dmg` universale firmato, firma l'aggiornamento e pubblica la release con `latest.json`, da cui le app installate si aggiornano. Vedi [Rilascio per macOS](rilascio-macos.md).

Non pushare mai su GitHub i tag del vecchio repository GitLab: puntano alla storia interna, che non è pubblica.

All'avvio della nuova versione l'app mostra una volta l'avviso «Aggiornato alla vx.y.z». Il confronto avviene con `localStorage["connector:lastSeenVersion"]`, la versione arriva da `__APP_VERSION__` definita in `vite.config.ts`.

## Convenzioni

- **Lingua**: interfaccia e messaggi d'errore all'utente in italiano; codice e commenti in inglese.
- **Nuovo comando**: funzione nel driver, `#[tauri::command]` in `commands.rs`, registrazione in `lib.rs`, wrapper tipizzato in `src/lib/api.ts`.
- **Operazioni lunghe**: comando `*_start` con `jobId` e `Channel<JobEvent>`, avviato con `spawn_job` e lato UI con `startJob`.
- **Azioni distruttive**: conferma nell'interfaccia (rinforzata in produzione) e, quando possibile, controllo anche nel backend. Vedi [Sicurezza](sicurezza.md).
- **Segreti**: mai in `ConnectionConfig`, nei log, negli errori o nella cronologia.
- **Interfaccia**: classi Tailwind; `.field`, `.btn` e `.label` in `src/index.css`. Ogni strumento con aggiornamento periodico deve rispettare `useActive()` (pausa quando la connessione non è visibile).
- **Guida**: ogni funzione visibile all'utente va descritta in `docs/manuale` (vedi [Manuale utente](manuale.md)).
