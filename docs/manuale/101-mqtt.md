# MQTT

Una risorsa **MQTT** è un broker (Mosquitto, EMQX, HiveMQ, RabbitMQ…) raggiunto dal server, come i database: se il server ha il tunnel SSH, il broker si indica come lo vede il server (di solito `127.0.0.1:1883`). Serve per guardare cosa passa sui topic e per mandare messaggi a mano, come con MQTTX.

![Il broker MQTT: sottoscrizioni, albero dei topic, dettaglio e pubblicazione](img/mqtt.jpg)

> [!NOTE]
> Sui server di **produzione** ogni pubblicazione chiede conferma e finisce nel [registro di produzione](12-sicurezza.md#registro-produzione).

## Aggiungere un broker

Dalla Panoramica del server, **Aggiungi risorsa** e tipo **MQTT (broker)**:

- **Host** e **Porta**: 1883, oppure 8883 con TLS (la porta cambia da sola se non l'hai modificata).
- **Utente** e **Password**, se il broker li chiede. La password resta nel portachiavi del Mac.
- **Protocollo**: MQTT 5 (predefinito) o MQTT 3.1.1 per i broker più vecchi. Se la connessione viene rifiutata con «versione del protocollo», prova l'altra.
- **Opzioni MQTT**:
  - **Client ID**: vuoto = `skipper-` più otto caratteri casuali a ogni connessione, così due finestre non si scollegano a vicenda. Mettine uno fisso solo se il broker lo richiede (permessi per client id) o per la sessione persistente.
  - **Sessione pulita**: togliendola il broker ricorda le sottoscrizioni e tiene i messaggi QoS 1 e 2 arrivati mentre eri scollegato (serve un Client ID fisso).
  - **TLS**: con le autorità di sistema, con un **certificato CA** incollato in PEM, oppure **accettando qualunque certificato** (broker con certificato autofirmato: cifra ma non verifica chi risponde). Anche attraverso il tunnel SSH il certificato si controlla sul nome vero del broker. Il **certificato client** (PEM) con la sua chiave serve ai broker che autenticano così; a differenza delle password, la chiave resta salvata nelle impostazioni della risorsa.
  - **Last will**: il messaggio che il broker pubblica se Skipper si scollega senza salutare.

**Prova** si collega al broker e controlla le credenziali.

## Sottoscrizioni

A sinistra scrivi un topic e premi **Iscriviti** (o Invio): vale per questa sessione. Con la **stella** (o ⌘Invio) il topic viene anche **salvato** e si riattiva da solo a ogni connessione. I filtri seguono le regole MQTT: `+` vale un livello (`sinlog/+/stato`), `#` tutto quello che segue (`sinlog/#`); `#` da solo riceve tutto il broker, da usare con cautela in produzione.

Per ogni topic dell'elenco:

- la **casella** disattiva o riattiva il topic: spento resta nell'elenco in grigio, pronto da riaccendere con un clic. Un topic salvato resta spento anche alle connessioni successive; uno al volo resta nell'elenco fino alla chiusura dell'app;
- il **pallino** è il colore dei suoi messaggi (clic per cambiarlo, sui topic salvati);
- la **stella** salva o toglie il salvataggio; la **×** rimuove il topic dall'elenco (se è salvato chiede conferma);
- clic sul topic filtra i messaggi.

Col **tasto destro** su un topic: **Modifica…** (topic, QoS e colore; se cambi il topic Skipper annulla la sottoscrizione vecchia e fa quella nuova), **Disattiva** / **Attiva**, **Salva** / **Non salvare più**, **Filtra i messaggi**, **Copia topic** e **Rimuovi**.

Se il broker rifiuta una sottoscrizione (permessi), un avviso giallo compare fra i messaggi. Se la connessione cade, Skipper riprova da solo ogni pochi secondi e ripristina le sottoscrizioni.

## Messaggi e albero

**Messaggi** mostra quello che arriva, i più recenti in alto: ora, colore del topic, topic, **R** se è un messaggio *retain* (conservato dal broker e mandato appena ti iscrivi), il QoS se diverso da 0 e il contenuto. Si tengono gli ultimi 5000; il **filtro** cerca nel topic e nel contenuto, **pausa** ferma la lista (l'albero continua ad aggiornarsi), la gomma pulisce tutto e la freccia **esporta** i messaggi mostrati in JSON o CSV.

**Albero** dispone i topic ricevuti per livelli, come MQTT Explorer: per ognuno l'ultimo valore e il numero di messaggi (sui rami, la somma). Iscriviti a `#` per vedere com'è fatto un broker che non conosci, compresi i messaggi retain.

Clic su un messaggio (o su un topic dell'albero) apre il **dettaglio**: JSON indentato, testo grezzo, esadecimale o base64, la dimensione e, con MQTT 5, le proprietà (content type, response topic, correlation data, proprietà utente). Da qui:

- **Ripubblica** manda di nuovo lo stesso messaggio, con lo stesso retain e QoS;
- **Modifica e invia** lo copia nella barra di pubblicazione per cambiarlo prima;
- il pulsante di copia mette il contenuto negli appunti.

## Pubblicare

In basso: topic, **QoS**, **retain**, come leggere il payload (**testo / JSON**, **esadecimale**, **base64**) e il payload. ⌘Invio o **Pubblica** per inviare. Un JSON non valido viene segnalato (si può inviare lo stesso) e **Formatta** lo indenta. Con MQTT 5, **proprietà** aggiunge content type, response topic, correlation data e proprietà utente (`chiave=valore`, una per riga).

> [!TIP]
> Un messaggio **vuoto** con **retain** cancella il messaggio conservato su quel topic.

- **Cronologia**: gli ultimi **50** messaggi inviati a questo broker; lo stesso messaggio reinviato sale in cima invece di ripetersi. Clic per rimetterlo nella barra.
- **Modelli**: messaggi salvati con un nome, per questo broker o per **tutti i broker** (es. «Riavvia linea»). **Salva il messaggio come modello…** salva quello nella barra.
