# Desktop remoto

Per vedere lo schermo di un PC Windows, di un pannello operatore o di una macchina della rete del cliente, o del server stesso, dentro Skipper, aggiungi al server una risorsa **Desktop remoto (RDP, Windows)** o **Schermo VNC (pannelli, HMI, Linux)**. Come per i database, avviandola Skipper apre da solo l'inoltro verso il device dentro la connessione SSH al server: non serve accendere prima un [tunnel](0955-tunnel.md).

Per cominciare c'è una **[guida passo passo](guida:desktop-remoto)**, che si apre anche dal pulsante **Guida** sopra ogni schermo.

## Aggiungere un desktop

Nella Panoramica del server, **Aggiungi risorsa** e come **Tipo** scegli **Desktop remoto (RDP, Windows)** o **Schermo VNC (pannelli, HMI, Linux)**. Poi:

- **Device**: l'indirizzo del PC o del pannello come lo vede il server, per esempio `192.168.1.50`. `127.0.0.1` è lo schermo del server stesso. Un server senza SSH lo raggiungi direttamente, per esempio con NetBird.
- **Porta**: `3389` per il desktop remoto, `5900` per VNC (il pannello può usarne un'altra, per esempio `5901`).
- **Utente** e **Password**: per il desktop remoto l'utente Windows, anche nella forma `DOMINIO\utente`. Molti pannelli VNC chiedono solo la password: l'utente resta vuoto.

**Test connessione** controlla che il server raggiunga il device e che sulla porta risponda davvero un desktop remoto o un server VNC. Per il desktop remoto dice anche se il PC chiede l'accesso con NLA.

Nello strumento **Tunnel**, un tunnel di tipo **Altro** verso la porta `3389` o `5900` ha il pulsante **Crea risorsa desktop**, che apre il modulo già compilato con device e porta.

## VNC: lo schermo dentro Skipper

Lo schermo si apre nella scheda della risorsa e si può affiancare a un altro server o risorsa. Nella barra sopra lo schermo:

- **Comandi attivi** / **Solo visione**: lo schermo si apre con mouse e tastiera attivi, anche sui server di produzione. In solo visione non arrivano al device: utile per guardare un pannello senza rischiare un clic che muova una macchina.
- **Zoom** (il pulsante con la lente): **Adatta** mostra tutto lo schermo con le sue proporzioni, con delle bande (bianche o nere secondo il tema) ai lati o sopra e sotto; **50%**…**200%** lo mostrano a quella misura (100% sono i pixel reali) e, se è più grande della scheda, si scorre con le barre. Lo schermo non viene mai deformato. Con lo schermo attivo funzionano anche ⌘+, ⌘− e ⌘0 (Adatta). Lo zoom scelto è ricordato per ogni risorsa.
- **Ctrl+Alt+Canc** lo manda al device.
- **Appunti** manda al device il testo copiato su questo computer: poi lo incolli lì. Quando copi qualcosa sul device compare **Testo dal device**, che lo copia qui.
- Il pulsante con le frecce apre lo schermo intero: diventa **Riduci**, che torna alle dimensioni della scheda (anche con Esc). Quello circolare ricollega lo schermo.
- **Condivisione schermo** apre lo stesso schermo nell'app di macOS, se preferisci.

Se il device chiede una password che la risorsa non ha, o la password è sbagliata, Skipper lo dice nella scheda: la correggi con **Modifica**. Se lo schermo non si collega entro 20 secondi, sotto il messaggio ci sono i **Dettagli del collegamento**: fin dove è arrivato e cosa ha risposto il server VNC (versione, tipi di sicurezza). Sono utili da mandare a chi ti aiuta. Con i server **RealVNC**, che cifrano la connessione, Skipper accetta da solo la chiave del server, perché la connessione passa già dentro il tunnel SSH.

## Desktop remoto di Windows dentro Skipper

Anche lo schermo di un PC Windows si apre nella scheda della risorsa, affiancabile. Skipper entra con l'utente e la password della risorsa, anche con l'accesso protetto (NLA) che i PC Windows chiedono di solito. Il PC tiene una **risoluzione fissa**: le sue finestre non si spostano quando allarghi, stringi o affianchi la scheda, e non cambiano tra una connessione e l'altra. La prima volta è quella dello schermo del Mac; nel menu dello zoom, sotto **Risoluzione del PC**, **Adegua alla scheda** la porta alla misura attuale della scheda (le finestre del PC si riadattano) e **Schermo del Mac** torna a quella dello schermo. La scelta è ricordata per quel PC.

La barra sopra lo schermo è come quella di VNC: **Comandi attivi** / **Solo visione**, lo **zoom**, **Ctrl+Alt+Canc**, **Win** (il tasto Windows, per il menu Start), schermo intero e ricollega.

**Gli appunti sono condivisi**, senza pulsanti, per testo e immagini:

- copi sul Mac (⌘C), torni sullo schermo del PC e incolli con **Ctrl+V**. Skipper manda gli appunti al PC quando lo schermo prende il focus (ci clicchi, o torni su Skipper) e quando premi Ctrl;
- copi sul PC con **Ctrl+C** e trovi subito il testo o l'immagine negli appunti del Mac (⌘V);
- **file**: copi file o cartelle nel Finder (⌘C), clicchi sullo schermo del PC e incolli con **Ctrl+V** nella cartella che vuoi di Esplora file. Skipper li prepara negli appunti del PC quando lo schermo prende il focus; con file grandi ci mette qualche istante, e se il primo Ctrl+V non fa niente riprova. Finché non li incolli restano negli appunti del PC: se intanto copi altro, il nuovo contenuto li sostituisce.

Sul PC si usano i tasti di Windows: Ctrl per copiare e incollare, ⌘ è il tasto Windows (c'è anche il pulsante **Win**).

Se il collegamento non riesce, Skipper dice perché: password errata, utente senza il permesso di usare il desktop remoto, PC che non risponde. Dopo 30 secondi senza schermo compaiono i **Dettagli del collegamento**. Il pulsante **ⓘ** nella barra mostra cosa sa lo schermo (misura del desktop chiesta al PC e della scheda, forme del cursore ricevute dal PC) e, sotto **Appunti e file**, cosa è passato negli appunti nei due versi e i passi dei file messi sul Desktop: **Copia** le copia per mandarle a chi ti aiuta.

Se Skipper si riapre con un desktop remoto in una scheda non visibile, si collega quando apri quella scheda: così il PC riceve la misura giusta e non allarga le finestre aperte a tutto schermo.

### File da e verso il PC

I file passano attraverso gli appunti del desktop remoto, come quando copi e incolli tra due cartelle:

- **Mandare file al PC**: trascina file o cartelle dal Finder sullo schermo, oppure premi **Invia file** e sceglili. Li trovi sul **Desktop del PC**: Skipper apre il Desktop in Esplora file (Win+R, `shell:Desktop`) e incolla da solo, e la barra dice «metto i file sul Desktop del PC…». Non toccare tastiera e mouse sullo schermo finché i file non sono arrivati: un tasto o un clic ferma Skipper. Quando i file sono arrivati Skipper richiude la finestra del Desktop che aveva aperto; se nel frattempo hai usato il PC la lascia aperta, perché in primo piano potrebbe esserci un'altra finestra. Skipper manda solo tasti: se Win+R è bloccato, il PC è lento o è sulla schermata di accesso, i tasti finiscono dove c'è il cursore sul PC (per esempio «shell:Desktop» scritto in un documento aperto), quindi manda i file con il PC sbloccato. Se i file non partono, Skipper lo dice e restano pronti negli appunti del PC: apri una cartella in Esplora file e premi **Ctrl+V**. In **Solo visione** Skipper non manda tasti al PC e i file vanno sempre incollati a mano.
- **Ricevere file dal PC**: sul PC seleziona file o cartelle in Esplora file e premi **Ctrl+C**. Nella barra compare **File dal PC (n)**: un clic li salva nella cartella Download, l'icona accanto sceglie un'altra cartella (ricordata per quel PC) e la lente mostra nel Finder l'ultimo file ricevuto.

Le cartelle mantengono le sottocartelle, un file con lo stesso nome non viene sovrascritto (diventa «nome (2)») e ogni file può arrivare a 2 GB. Dentro Skipper non c'è una cartella condivisa (`\\tsclient`): per quella serve Windows App. Con VNC i file non passano, il protocollo non lo prevede.

### Windows App

Se qualcosa non va dentro Skipper, per esempio un PC vecchio che accetta solo la vecchia sicurezza RDP, nella barra c'è sempre **Windows App** (ex Microsoft Remote Desktop, dall'App Store). Apre un file `.rdp` con l'indirizzo dell'inoltro su questo computer (per esempio `127.0.0.1:53389`) e l'utente della risorsa. Windows App non legge la password dal file: il pulsante con la chiave la copia, la incolli quando la chiede, e gli appunti si svuotano dopo 30 secondi. In Windows App i file passano con una **cartella condivisa**: nelle impostazioni del PC (tasto destro → **Modifica** → **Cartelle**) scegli una cartella del Mac, che sul PC compare in Esplora file come `\\tsclient\NomeCartella`.

L'inoltro resta aperto finché la risorsa è connessa: **Disconnetti** lo chiude e chiude anche le sessioni aperte.

## Team

La risorsa fa parte del server: se il server è [condiviso con il team](021-team.md), i colleghi la vedono con la sua password, come le altre risorse.
