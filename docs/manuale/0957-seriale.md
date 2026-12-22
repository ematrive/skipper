# Seriale

**Seriale**, in [Questo Mac](093-questo-mac.md), collega Skipper a un dispositivo con una porta seriale, come fa l'app Serial. Per esempio:

- la console di uno switch, di un router, di un firewall o di un UPS;
- una scheda come Arduino o ESP32, un modem o un modulo con i comandi AT;
- un PLC, una bilancia o un lettore che parla un protocollo binario, come Modbus RTU.

Il dispositivo può essere collegato al Mac con un adattatore USB-seriale, oppure stare dietro un **server seriale di rete** in modalità TCP (Moxa, Lantronix).

Ogni porta aperta ha una scheda. La vedi come **terminale** o come **messaggi** con l'ora, in testo o in esadecimale.

## Porte e profili

A sinistra ci sono le **Porte** del Mac. L'elenco si aggiorna da solo quando colleghi o scolleghi un adattatore. Accanto al nome c'è quello che il nome dice dell'adattatore:

- **FTDI o Prolific**, con il numero di serie dell'adattatore;
- **Silicon Labs CP210x**;
- **WCH CH340**;
- **USB CDC**: Arduino, ESP32 e modem.

Per gli adattatori più comuni macOS ha già i driver, quindi non c'è niente da installare. Un pallino verde indica una porta già aperta in Skipper.

Clicca una porta e scegli le impostazioni:

- **Velocità (baud)**: 9600 per la maggior parte delle console di rete, 115200 per le schede. Un valore fuori elenco si scrive a mano.
- **Bit di dati, parità, bit di stop**: di solito **8N1**.
- **Controllo di flusso**: nessuno, hardware (RTS/CTS) o software (XON/XOFF).
- **Fine riga in invio**: quello che Invio manda al dispositivo, cioè CR (il predefinito, come un terminale), CR LF, LF o niente.
- **Un \n ricevuto va anche a capo**: per le schede che mandano solo `\n`. Senza, le righe vanno a scaletta.
- **Eco locale**: mostra anche quello che scrivi, per i dispositivi che non lo rimandano indietro.
- **Pausa tra i caratteri**: alcuni dispositivi con un buffer piccolo perdono i caratteri incollati troppo in fretta.
- **Salva come profilo**: con un nome, come «Switch HP ufficio», la porta e le impostazioni restano tra i **Profili**. Il profilo tiene anche i [comandi rapidi](#inviare).

Un clic su un profilo apre la sua porta. Se una porta ha un profilo, si apre con quello. Con il tasto destro sul profilo trovi **Modifica…** ed **Elimina…**.

**Server seriale di rete (TCP)…** apre un server seriale dal suo indirizzo, come `10.0.0.20:4001`. Velocità e formato si impostano sul server seriale stesso. Break, DTR e RTS non ci sono: con il TCP grezzo non arrivano al dispositivo.

Una porta si apre in una scheda sola, e le schede non tornano dopo il riavvio di Skipper: si riaprono dai profili. Chiudendo una finestra di Skipper si chiudono anche le sue porte. Se un altro programma la sta usando (`screen`, Arduino IDE, un altro terminale seriale), Skipper lo dice: chiudi l'altro e riprova.

## La barra della porta

In alto nella scheda ci sono lo stato (**aperta**, **chiusa**), la porta e:

- la **velocità**, che cambia senza chiudere la porta, e il formato, come `8N1`;
- **Impostazioni** (l'ingranaggio): le stesse di quando si collega, più il nome della scheda. Se la scheda viene da un profilo, le modifiche restano nel profilo.
- **DTR** e **RTS**, che si accendono e si spengono con un clic. Molte schede si riavviano quando DTR cambia.
- **Break**, di mezzo secondo: serve per entrare nel ROM monitor dei Cisco e per il recupero della password di molti apparati.
- **CTS DSR CD RI**: le linee del modem, in verde quando sono attive.
- **Terminale** e **Messaggi**: come vedere la porta.
- **Registra**: tutto quello che passa va in un file del Mac, una riga per riga ricevuta (`<`) e per invio dalla barra o dai comandi rapidi (`>`), ognuna con la sua ora. I tasti che batti nel terminale non vengono registrati, quindi nemmeno una password scritta al login di una console; nel file c'è solo quello che il dispositivo rimanda indietro. I byte che non sono testo compaiono come `\x02`. Durante la registrazione il tasto diventa **REC**; cliccalo per fermarla.
- **Pulisci**, che svuota la scheda.

Se l'adattatore viene scollegato, la barra gialla lo dice e la porta **si riapre da sola** quando l'adattatore torna con lo stesso nome. **Riconnetti** la riapre subito.

## Terminale

Il terminale funziona come quello del Mac, con i colori e i menu delle console (VT100, xterm). Quello che scrivi va subito al dispositivo e Invio manda la fine riga scelta.

- <kbd>⌘</kbd> <kbd>F</kbd> cerca nell'output;
- <kbd>⌘</kbd> <kbd>C</kbd> copia la selezione, <kbd>⌘</kbd> <kbd>V</kbd> incolla;
- <kbd>⌘</kbd> <kbd>K</kbd> pulisce;
- <kbd>⌘</kbd> <kbd>+</kbd> e <kbd>⌘</kbd> <kbd>−</kbd> ingrandiscono e rimpiccioliscono.

**Console di un PC Linux** (una APU, un server senza video). Se all'avvio compare la stessa scritta ripetuta, come `Ubuntu 16.04. . . .`, la porta funziona: è la schermata di avvio animata di Linux, che su una seriale non riesce a ridisegnarsi al suo posto. Premi Invio per vedere se c'è già il login, oppure Esc per i messaggi di avvio. Per toglierla, nella configurazione di GRUB del dispositivo (`/etc/default/grub`, poi `sudo update-grub`) leva `quiet splash` e aggiungi `console=ttyS0,115200n8`, con la velocità scelta in Skipper.

## Messaggi

**Messaggi** elenca quello che passa, uno per riga, con l'ora al millesimo di secondo. I messaggi ricevuti hanno ←, quelli inviati → su fondo azzurro.

- **Testo**, **Hex** o **Entrambi**. Nel testo i caratteri di controllo si vedono: ␍ è CR, ␊ è LF, gli altri compaiono come `\x02`.
- Un messaggio ricevuto si chiude a fine riga, oppure dopo una **pausa** senza byte (50 ms di partenza). Per i protocolli binari, come Modbus RTU, la pausa è quello che separa le risposte.
- **Filtra** cerca nel testo e nell'esadecimale.
- **TXT** e **CSV** esportano i messaggi mostrati, con ora, direzione, testo ed esadecimale.

## Inviare

In fondo alla scheda c'è la barra di invio, con due modi:

- **Testo**: viene aggiunta la fine riga scelta.
- **Hex**: i byte esatti, scritti come `01 03 00 00 00 0A C5 CD`, `0x01,0x03` o `0103`.

Invio manda il messaggio; ↑ e ↓ ripropongono i messaggi già inviati.

I **comandi rapidi** sono i tasti accanto alla barra, come `AT+RST`, `show interfaces` o una richiesta Modbus in esadecimale. **+** ne aggiunge uno, il tasto destro lo toglie. Stanno nel profilo della porta: senza profilo durano finché la scheda resta aperta.

## Claude Code e la seriale

Con l'[accesso da Claude Code](103-agenti.md#accesso-da-claude-code), Claude Code può aiutarti con un dispositivo collegato:

- con **Vede cosa hai aperto**, elenca le porte aperte in Skipper e legge gli ultimi byte arrivati e inviati. Nel testo password e dati personali sono mascherati; se li chiede in esadecimale riceve i byte così come sono. I tasti battuti nel terminale non li vede.
- con **Propone modifiche**, propone cosa inviare. In Skipper compare **Claude Code vuole inviare sulla porta seriale**, con il testo, i byte esatti in esadecimale e il motivo. Parte solo con **Invia**, e quello che il dispositivo risponde torna a Claude Code. Con **Rispondi…** gli scrivi una domanda o una precisazione («prima manda il reset»): non parte niente, Claude Code ti risponde e, se serve, ripropone.

Claude Code non apre e non chiude porte: usa solo quelle che hai aperto tu. Gli strumenti della seriale sono per il Claude Code dei tuoi progetti, non per la chat dell'Assistente; le sessioni di Claude Code già aperte li vedono dopo un riavvio.
