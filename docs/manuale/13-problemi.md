# Risoluzione dei problemi

## La connessione non parte

1. Premi **Modifica** e poi **Test connessione**: il messaggio d'errore dice in quale passaggio si è fermata (SSH o database).
2. Controlla che **NetBird** sia attivo e che il nome dell'host SSH sia raggiungibile. Se l'errore finisce con una frase «NetBird: …», quella è la causa: client del Mac spento o da riconnettere, server offline o col login scaduto. Vedi [NetBird](11-multi-cliente.md#netbird).
3. Con l'autenticazione **ssh-agent** la chiave deve essere caricata: nel Terminale `ssh-add -l` deve elencarla, altrimenti caricala con `ssh-add ~/.ssh/id_ed25519`.
4. Con il tunnel SSH l'host del database è quello **visto dal server**: quasi sempre `127.0.0.1`, non il nome del server.
5. Prova a collegarti dal Terminale: `ssh utente@nome-server`. Se non funziona lì, il problema non è in Skipper.

## «Prima connessione a …» / chiave del server cambiata

- **Prima connessione**: Skipper mostra l'impronta della chiave del server. Se il server è quello giusto premi **Fidati e connetti**: la chiave viene salvata in `~/.ssh/known_hosts`.
- **Chiave cambiata**: il server ha una chiave diversa da quella salvata. Succede dopo una reinstallazione, ma potrebbe anche essere un attacco. Verifica con chi gestisce il server; se il cambio è legittimo, rimuovi la vecchia chiave con `ssh-keygen -R nome-server` e riconnettiti.

## «potresti non avere i permessi»

Nella gestione utenti l'avviso indica che l'utente della connessione sembra non avere i privilegi per gestire gli account. Prova comunque: se il server rifiuta, il messaggio spiega quale privilegio manca. Per gestire gli utenti serve un utente amministratore (es. `CREATE USER` e `GRANT OPTION` su MySQL, `CREATEROLE` su PostgreSQL).

## Il dump fallisce

- **mysqldump/pg_dump non trovato**: gli strumenti non sono installati sul server. Se il database gira in Docker indica il nome del container nel campo **Container Docker**.
- **Accesso negato**: l'utente della connessione non ha tutti i privilegi necessari per il dump (lettura di tabelle, viste e trigger; per le procedure servono privilegi aggiuntivi). Se le procedure non ti servono togli «procedure e funzioni» e riprova.
- Controlla gli **avvisi** nel pannello attività.

## Le modifiche alla griglia sono sparite

Le modifiche in sospeso vengono scartate se ricarichi, cambi pagina, ordini o filtri prima di premere **Applica**. Applica prima di spostarti.

## Non posso modificare una tabella dalla griglia

La modifica dalla griglia richiede una **chiave primaria**. Per le tabelle senza chiave e per le viste usa l'editor SQL.

## Redis: non vedo tutte le chiavi

Le chiavi vengono caricate a blocchi: premi **Carica altre chiavi** finché il contatore non perde il «+». Controlla anche di essere sul **DB** giusto.

## Un file non si scarica da una pagina web

I file scaricati dalle [pagine web](0935-pagine-web.md) finiscono in **Download** e il loro nome compare nella barra della pagina. Se dopo il clic non succede niente, o il file si apre nel browser invece di scaricarsi, accendi i [log di diagnostica](14-impostazioni.md#diagnostica), riprova e manda il file esportato: dice dove è andato il clic (download, navigazione, finestra nuova).

## Il manuale non risponde alla mia domanda

Scrivi a chi mantiene Skipper indicando cosa stavi facendo e il messaggio d'errore completo (si può selezionare e copiare). Se il problema si ripete, accendi i [log di diagnostica](14-impostazioni.md#diagnostica), riproducilo e allega il file esportato.
