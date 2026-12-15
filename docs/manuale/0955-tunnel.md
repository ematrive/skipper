# Tunnel

Molti clienti hanno nella loro rete locale device che dall'esterno non si raggiungono: il PC con il desktop remoto, Node-RED, i pannelli web di macchine e sensori (Shelly, inverter, PLC). Il server del cliente però li vede. Lo strumento **Tunnel** del server porta una porta di questi device su una porta di questo computer, passando per la connessione SSH al server. Accendi il tunnel quando ti serve e lo spegni quando hai finito.

> [!TIP]
> Per il Node-RED del server o di un PC del cliente conviene una risorsa [Node-RED](1021-node-red.md): l'editor si apre dentro Skipper senza accendere niente, e gli agenti e Claude Code possono leggere i flussi e proporre modifiche.

È quello che si faceva con **socat** e un file `tunnels.conf` sul server, ma senza installare né lasciare acceso niente sul server: l'inoltro lo fa Skipper, dentro la connessione SSH che usa già per il resto, e finisce quando lo spegni o esci da Skipper. Nessuna porta resta aperta sulla rete NetBird.

## Aggiungere un tunnel

Apri il server e scegli **Tunnel** nella barra degli strumenti (oppure dalla Panoramica, in **Strumenti del server**). Con **Aggiungi tunnel** scrivi:

- **Nome**: come lo riconosci, per esempio «Node-RED reparto».
- **Device**: l'indirizzo del device nella rete del cliente, come lo vede il server (per esempio `192.168.1.69`).
- **Porta del device**: la porta del servizio sul device (`1880` per Node-RED, `80` per un pannello web, `3389` per il desktop remoto).
- **Tipo**: **Web (http)** o **Web (https)** per le pagine web, **Altro** per tutto il resto (desktop remoto, MQTT, Modbus…). Scrivendo la porta Skipper propone il tipo più probabile.
- **Porta su questo computer**: dove trovi il device su questo computer, all'indirizzo `127.0.0.1`. Lasciala vuota e Skipper ne sceglie una libera. Con **Libera** cerca la prima porta libera a partire da quella scritta.

Una riga di `tunnels.conf` come `11880|192.168.1.69|1880|Node-RED reparto` diventa: nome «Node-RED reparto», device `192.168.1.69`, porta del device `1880`, porta su questo computer `11880`.

Le porte su questo computer di uno stesso server devono essere tutte diverse. Due server diversi possono usare la stessa porta (per esempio `3389` per il desktop remoto di due clienti), ma solo uno alla volta può avere quel tunnel acceso.

La matita modifica un tunnel e il cestino lo toglie. Se il tunnel è acceso e ne cambi le impostazioni, Skipper lo spegne: lo riaccendi con quelle nuove.

Per aggiungere un tunnel simile a uno che c'è già (stesso device con un'altra porta, un'altra macchina dello stesso tipo) usa **Duplica**, l'icona accanto a quella di copia: sotto il tunnel si apre il modulo con gli stessi dati, il nome seguito da «(copia)» e come porta su questo computer la prima libera dopo quella dell'originale (per esempio `11884` dopo `11883`). Cambia quello che serve e salva: il nuovo tunnel compare subito sotto l'originale.

Per cambiare l'ordine dei tunnel trascina la maniglia ⋮⋮ che compare a sinistra passando il mouse sulla riga; Esc annulla il trascinamento. Se il server è condiviso con il team, anche l'ordine è condiviso.

## Accendere, aprire, spegnere

Il pulsante rotondo a sinistra accende e spegne il tunnel. Acceso diventa verde e mostra quante connessioni stanno passando. Passando il mouse vedi da quando è acceso e quanti dati ha trasferito. Se l'ultima connessione al device non è riuscita (device spento, porta sbagliata) l'errore compare sotto il tunnel.

Per le pagine web:

- **Apri** apre `http://127.0.0.1:porta` nel browser;
- **In Skipper** la apre dentro Skipper, come una delle [pagine web](0935-pagine-web.md), che puoi anche affiancare a un server. La pagina viene aggiunta alle Pagine web la prima volta (con il nome del server e del tunnel) e poi riusata, con il suo zoom e le password salvate.

Entrambi accendono il tunnel se è spento. Per gli altri tipi l'icona di copia copia `127.0.0.1:porta`. Per il **desktop remoto**, in Windows App (ex Microsoft Remote Desktop) aggiungi un PC con quell'indirizzo, per esempio `127.0.0.1:3389`.

Quando accendi un tunnel Skipper controlla subito che il server raggiunga il device. Se non ci riesce lo dice e il tunnel resta spento. Se la porta di questo computer è già usata da un altro programma, o da un tunnel di un altro server, Skipper dice quale.

**Spegni tutti** in alto spegne i tunnel del server. Spegnere un tunnel chiude anche le connessioni aperte, per esempio una sessione di desktop remoto.

## Dove si vedono i tunnel accesi

- Nella **Panoramica** del server, nel riquadro **Tunnel**, con l'interruttore e i pulsanti per aprirli.
- Nella barra degli strumenti del server, con un pallino verde su **Tunnel**, e nella barra laterale, con il pallino verde del server. Col tasto destro sul server, **Tunnel** apre lo strumento e **Spegni i tunnel** spegne quelli accesi. Lo strumento si apre anche da ⌘K («nome del server · Tunnel»).
- Nel menu dell'icona di Skipper nella **barra dei menu**: ogni tunnel acceso, con la porta, e **Spegni tutti i tunnel**. Un clic su un tunnel apre lo strumento Tunnel del suo server.

I tunnel ascoltano solo su questo computer (`127.0.0.1`): gli altri computer della rete non li vedono. Per i tunnel **web (http)** Skipper controlla anche il nome con cui la pagina viene chiesta: passano `127.0.0.1`, `localhost`, i nomi che finiscono in `.localhost` e quelli di `/etc/hosts` che puntano a questo computer. Così un sito aperto nel browser non può leggere il device facendo puntare il proprio nome a `127.0.0.1`. Un altro nome riceve l'errore 421. Si spengono quando esci da Skipper (chiudere la finestra non basta: Skipper resta nella barra dei menu) e non si riaccendono da soli all'avvio, salvo aprire una pagina interna creata con **In Skipper**, che riaccende il suo tunnel. Se la connessione SSH cade (cambio di rete, Mac in stop) il tunnel resta acceso e la connessione successiva riapre la sessione SSH.

## Da Claude Code

Con l'[accesso da Claude Code](103-agenti.md#accesso-da-claude-code) e **Propone modifiche** acceso, puoi chiedere al Claude Code del Mac di aggiungere i tunnel per te, per esempio «con Skipper, aggiungi su gw-cliente i tunnel di questo tunnels.conf» o «aggiungi il Node-RED del PC forni, 192.168.1.69:1880». Claude Code li propone con `propose_tunnel` e Skipper mostra il dialogo **Claude Code propone nuovi tunnel**, con il motivo e per ogni tunnel device, porta e porta su questo computer. Le porte che Claude Code non indica le sceglie Skipper, come quando lasci vuoto il campo.

Con **Aggiungi** i tunnel entrano nello strumento Tunnel del server, spenti; con **Rifiuta** no, e Claude Code legge il motivo che scrivi; con **Rispondi…** gli fai una domanda o una precisazione («usa la porta 5433») senza rifiutare, e lui risponde e ripropone. Un tunnel verso un device e una porta che il server ha già viene rifiutato. Allo stesso modo, con `propose_resource`, Claude Code propone una risorsa nuova, come lo **Schermo VNC** di un pannello: la password, se serve, la scrivi tu nel dialogo.

Claude Code può proporre tunnel e risorse su qualsiasi server salvato in Skipper, anche senza l'accesso degli agenti, perché non legge niente dal server. Il server deve essere quello che raggiunge davvero il device: spesso è il gateway nella rete del cliente, non il server in cloud.

## Team

L'elenco dei tunnel fa parte del server: se il server è [condiviso con il team](021-team.md), i colleghi vedono gli stessi tunnel e le loro modifiche arrivano con la sincronizzazione. Accenderli resta una scelta di ognuno, sul proprio computer. Se un collega cambia o toglie un tunnel che hai acceso, alla sincronizzazione successiva Skipper lo spegne.
