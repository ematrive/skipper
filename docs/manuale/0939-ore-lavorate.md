# Ore lavorate

Skipper ricostruisce quanto hai lavorato e su cosa a partire dalle sessioni di **Claude Code**, sui server dove sviluppi e su questo Mac, e lo offre a Claude per proporti le ore da registrare sul gestionale dei task (per esempio Tracker, collegato come [server MCP](104-assistente.md#server-mcp)).

## Da Claude Code

Chiedilo a parole al **Claude Code del terminale** sul Mac (con l'[Accesso da Claude Code](103-agenti.md#accesso-da-claude-code) attivo) o alla [chat dell'Assistente](104-assistente.md#server-mcp), che vedono anche il server MCP del gestionale. Per esempio:

- «Proponimi le ore lavorate di oggi da registrare in Tracker»;
- «Ore della settimana scorsa: abbina i task e mostrami la tabella».

Claude chiede a Skipper le ore (strumento `worklog_hours`), cerca i tuoi task sul gestionale e ti mostra la proposta. Registra solo dopo il tuo sì, con gli strumenti del gestionale; poi segna le righe come registrate in Skipper (`worklog_mark_registered`): non vengono riproposte e il task resta **ricordato** per quel progetto, così la volta dopo è già abbinato.

Se dici a Claude di non considerare mai un progetto («non contare mai le ore di progetto-x e blog, sono progetti personali»), lo aggiunge ai **progetti esclusi** (strumento `worklog_exclude`): è un'impostazione di Skipper, quindi vale per ogni chat successiva, per i box della dashboard e per il terminale. Le **Note** invece non cambiano quello che fa Claude: una regola scritta lì non viene riletta.

## Riepilogo a fine giornata

Con **Riepilogo a fine giornata** attivo (spento di serie, in Impostazioni → Assistente → Ore lavorate), nei giorni di lavoro, alla fine dell'ultima fascia oraria (di partenza le 18:00), arriva una notifica del Mac con le ore di oggi ancora da registrare: «Oggi 6 h 45 da registrare su 3 progetti, 1 h 15 non attribuite». In Skipper compare anche un riquadro in basso a destra con:

- **Registra con l'Assistente**: apre la chat dell'Assistente, che ti propone le ore di oggi da registrare;
- **30 min** e **1 ora**: lo stesso riepilogo più tardi, con i numeri aggiornati.

Arriva una volta al giorno e solo se c'è qualcosa da registrare. Se a quell'ora Skipper era chiuso, arriva quando lo riapri, nella stessa giornata.

## Come vengono contate le ore

Claude Code salva ogni sessione in `~/.claude/projects` con l'ora di ogni messaggio, la cartella del progetto e il branch git. Skipper legge solo questo (orari, cartella, branch, titolo della sessione e l'ultima richiesta), non il contenuto delle conversazioni; sui server lo fa via SSH con python3, con l'utente SSH del server.

- Due messaggi a meno di 15 minuti l'uno dall'altro sono lavoro continuo; una pausa più lunga chiude il blocco, che conta ancora 5 minuti dopo l'ultimo messaggio (il tempo per leggere e verificare).
- Conta solo il tempo nell'**orario di lavoro** (di partenza lun-ven 09:00-13:00 e 14:00-18:00).
- Se lavori a più progetti **in parallelo**, ogni minuto vale un minuto solo, diviso tra i progetti attivi in quel momento: due sessioni insieme per un'ora fanno mezz'ora ciascuna.
- Ogni giorno vale al massimo 8 ore; le ore sono arrotondate al quarto d'ora mantenendo il totale. Le ore che mancano al massimo (riunioni, telefonate, lavoro senza Claude Code) Claude te le segnala come non attribuite e può ripartirle sui progetti del giorno.

Un progetto è la coppia cartella + branch (sullo stesso server): due branch dello stesso repository sono due righe.

## Impostazioni

In **Impostazioni → Assistente → Ore lavorate**:

- **Giorni di lavoro** e **fasce orarie** (`09:00-13:00, 14:00-18:00`), **massimo al giorno**; pausa, coda e arrotondamento, in minuti.
- **Dove lavora Claude Code**: **Questo Mac** e i server SSH (per esempio la macchina di sviluppo). Sul server serve python3.
- **Riepilogo a fine giornata**: la notifica descritta [sopra](#riepilogo-a-fine-giornata).
- **Progetti esclusi**: mai contati né proposti. Ognuno è il nome di una cartella del percorso (`progetto-x` esclude `~/projects/progetto-x` e le sue sottocartelle, su ogni server, senza badare alle maiuscole) o un percorso intero (`/srv/www/muse`); separali con virgole.
- I **task ricordati** per progetto, ciascuno con **Dimentica**.
