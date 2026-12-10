# Desktop remoto passo passo

## Cosa puoi fare

Con una risorsa **Desktop remoto** vedi e comandi dentro Skipper lo schermo di:

- un **PC Windows** (desktop remoto, RDP), per esempio il PC dell'ufficio o quello di una macchina;
- un **pannello operatore**, un HMI o un PC Linux con **VNC**;
- il **server stesso**, se ha un desktop.

Skipper passa dalla connessione SSH al server del cliente: non serve accendere un tunnel né installare niente. Lo schermo si apre in una scheda del server e si può affiancare a un'altra.

![Lo schermo di un PC dentro Skipper](../manuale/img/desktop-rdp.jpg)

## 1. Aggiungi la risorsa

1. Apri il server del cliente e, nella **Panoramica**, premi **Aggiungi risorsa**.
2. Come **Tipo** scegli **Desktop remoto (RDP, Windows)** oppure **Schermo VNC**.
3. **Device**: l'indirizzo del PC o del pannello come lo vede il server (per esempio `192.168.1.50`). `127.0.0.1` è il server stesso.
4. **Porta**: `3389` per Windows, `5900` per VNC (alcuni pannelli usano `5901`).
5. **Utente** e **Password**: per Windows l'utente del PC, anche come `DOMINIO\utente`. Molti pannelli VNC chiedono solo la password.
6. **Test connessione** controlla che il device risponda, poi **Salva**.

Se hai già un **tunnel** verso quel device (porta 3389 o 5900), nello strumento Tunnel c'è **Crea risorsa desktop**, che compila tutto per te.

![Il modulo della risorsa](../manuale/img/desktop-modulo.jpg)

## 2. Collegati

Premi **Connetti** sulla risorsa (o fai doppio clic nella barra laterale). Skipper entra da solo con utente e password salvati.

La barra sopra lo schermo:

- **Comandi attivi** / **Solo visione**: con Solo visione guardi senza che mouse e tastiera arrivino al device;
- **Zoom** (il pulsante con la lente): **Adatta** mostra tutto lo schermo del device con le sue proporzioni, con delle bande ai lati o sopra e sotto; le percentuali (50%–200%, 100% sono i pixel reali) lo ingrandiscono e si scorre con le barre. Lo schermo non viene mai deformato. Sullo schermo funzionano anche ⌘+, ⌘− e ⌘0;
- **Ctrl+Alt+Canc** e, per Windows, **Win** (il menu Start);
- schermo intero e **ricollega**.

Il PC Windows tiene la sua risoluzione: le sue finestre non si spostano quando allarghi o affianchi la scheda. La prima volta è quella dello schermo del Mac; nel menu dello zoom, **Risoluzione del PC**, puoi adeguarla alla scheda o tornare allo schermo del Mac, e Skipper la ricorda per quel PC.

## 3. Copia e incolla

Con un **PC Windows** gli appunti sono condivisi, senza pulsanti:

- copia sul Mac (⌘C), clicca sullo schermo del PC e incolla con **Ctrl+V**;
- copia sul PC con **Ctrl+C** e incolla sul Mac con ⌘V;
- anche i **file**: copiali nel Finder con ⌘C, clicca sullo schermo del PC e incollali con **Ctrl+V** nella cartella che vuoi.

Sullo schermo del PC valgono i tasti di Windows: Ctrl per copiare e incollare, ⌘ è il tasto Windows.

Con **VNC**: copia il testo sul Mac, premi **Appunti** nella barra e incolla sul device; quando copi sul device compare **Testo dal device**, che lo copia sul Mac.

## 4. Manda file al PC Windows

1. **Trascina** i file (anche cartelle) dal Finder sullo schermo del PC, oppure premi **Invia file** e sceglili.
2. Lascia stare tastiera e mouse per un paio di secondi: Skipper apre il **Desktop** del PC in Esplora file e ci incolla i file.
3. La barra mostra l'avanzamento e alla fine un messaggio conferma l'invio.

Se il PC blocca Win+R o è lento, Skipper lo dice: i file sono pronti negli appunti del PC, apri una cartella in **Esplora file** e premi **Ctrl+V**.

![Invia file e File dal PC nella barra](../manuale/img/desktop-file.jpg)

## 5. Ricevi file dal PC Windows

1. Sul PC, in **Esplora file**, seleziona i file (o una cartella) e premi **Ctrl+C**.
2. Nella barra di Skipper compare **File dal PC (n)**.
3. Un clic li salva nella cartella **Download** del Mac. Con l'icona accanto scegli un'altra cartella: Skipper la ricorda per quel PC.
4. L'icona della lente mostra nel Finder l'ultimo file ricevuto.

Le cartelle copiate sul PC arrivano con le loro sottocartelle; un file con lo stesso nome non viene mai sovrascritto (diventa «nome (2)»). Il limite è 2 GB per file.

Con **VNC** i file non passano: il protocollo non lo prevede. Per i server usa lo strumento **File**.

## 6. Windows App e la cartella condivisa

Il pulsante **Windows App** nella barra apre lo stesso PC nell'app di Microsoft (ex Microsoft Remote Desktop), utile con i PC molto vecchi. Il pulsante con la chiave copia la password da incollare.

In Windows App i file passano con una **cartella condivisa**: nelle impostazioni del PC (tasto destro sul PC → **Modifica** → **Cartelle**) scegli una cartella del Mac. Sul PC la trovi in Esplora file come `\\tsclient\NomeCartella`.

## 7. Se qualcosa non va

- **Password errata** o **accesso negato**: correggi utente e password con **Modifica** sulla risorsa. Per Windows l'utente deve avere il permesso di usare il desktop remoto.
- **Lo schermo non si collega**: dopo qualche secondo compaiono i **Dettagli del collegamento**. Mandali (anche come screenshot) a chi ti aiuta.
- **PC molto vecchio**: se Skipper dice che il PC accetta solo la vecchia sicurezza RDP, usa **Windows App**.

Tutti i dettagli sono nel capitolo [Desktop remoto](../manuale/0956-desktop-remoto.md) del manuale.
