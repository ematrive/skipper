# Skipper

Client desktop (Tauri 2 + React) per database, Redis e server remoti, con tunnel SSH.

## Documentazione

- **[Novità e versioni](CHANGELOG.md)**: lo stesso testo è in app, in **Guida → Novità**.
- **Manuale utente**: [`docs/manuale`](docs/manuale/01-introduzione.md), lo stesso mostrato nell'app (**Guida**, <kbd>F1</kbd>).
- **Documentazione tecnica**:
  - [Architettura](docs/tecnico/architettura.md)
  - [Convenzioni](docs/tecnico/convenzioni.md)
  - [Note: decisioni, trappole e limiti](docs/tecnico/note.md)
  - [Sicurezza](docs/tecnico/sicurezza.md)
  - [Sviluppo e test](docs/tecnico/sviluppo.md)
  - [Come aggiornare il manuale e gli screenshot](docs/tecnico/manuale.md)
  - [Rilascio per macOS: .dmg, firma e notarizzazione](docs/tecnico/rilascio-macos.md)

## Sviluppo

```bash
pnpm install
pnpm tauri dev
```

## Ambiente di test

`dev/` contiene un server SSH, MySQL 8.4, Postgres 16 e Redis 8. I DB sono raggiungibili solo dal container SSH, come sui server dei clienti.

```bash
dev/setup.sh                       # genera la chiave e avvia i container
cd src-tauri && CONNECTOR_IT=1 cargo test --tests
# test ssh-agent: CONNECTOR_IT_AGENT=1 con dev/ssh/id_ed25519 caricata nell'agent (ssh-add)
```

Per provare l'app su questo ambiente, crea una connessione così:
- SSH: `127.0.0.1:2222`, utente `dev`, chiave `dev/ssh/id_ed25519`;
- MySQL: host `mysql` (porta 3306), utente `sinlog`, password `sinlogpw`, database `sinlog`;
- Postgres: host `postgres`, stesse credenziali;
- Redis: host `redis`, password `redispw`.
