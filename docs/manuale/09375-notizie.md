# Notizie

**Notizie** raccoglie in un posto solo le notizie degli argomenti che segui: tecnologia, intelligenza artificiale, sviluppo software, finanza, normative… Le legge dai feed RSS di testate e blog, italiani e inglesi, e le divide per **categoria**. Quando vuoi, Claude ti scrive uno **specchietto** in italiano con prima quello che ti interessa.

Si apre dalla barra laterale (**Notizie**, sotto Note) o da <kbd>⌘K</kbd> (**Notizie**). Come gli altri strumenti si può [fissare](01-introduzione.md#fissati) e **affiancare**, per esempio a destra di un server.

![La pagina Notizie: linguette delle categorie, elenco delle notizie e a destra lo specchietto di Claude](img/notizie.jpg)

Ognuno sceglie le sue categorie: restano su questo Mac, **non passano al team**, e passano al nuovo Mac con il [backup](14-impostazioni.md#backup-e-migrazione). Per darle a un collega c'è [Esporta](#esportare-e-importare).

## Categorie e fonti

La prima volta la pagina propone il **catalogo** (oppure **Crea una categoria con le tue fonti**): categorie pronte, ognuna con alcune fonti già controllate. Sono divise in tre gruppi:

- **Tecnologia, AI, Sviluppo**: Tecnologia, Intelligenza artificiale, AI (ricerca e modelli), Sviluppo software, Sicurezza informatica, Cloud e DevOps, Open source, Apple e macOS;
- **Economia e Finanza**: Economia, Finanza e mercati, Startup e impresa digitale;
- **Attualità e normative**: Italia, Mondo, Scienza, Normativa digitale.

Un clic su una scheda aggiunge la categoria; se ne possono scegliere quante vuoi. Più avanti il catalogo si riapre dal menu **⋯** in alto (**Aggiungi dal catalogo…**), dove c'è anche **Nuova categoria vuota…** per partire da zero.

Ogni categoria è una linguetta, con il numero delle notizie da leggere; **Tutte** le mette insieme. Tasto destro su una linguetta: **Fonti e interessi…**, **Aggiorna questa categoria**, **Segna tutte come lette**, **Sposta a sinistra/destra** ed **Elimina…** (con le sue notizie e i suoi specchietti). Il **+** dopo le linguette riapre il catalogo.

**Fonti** (o **Fonti e interessi…**) apre le impostazioni della categoria:

- **Nome**.
- **Cosa ti interessa**: scrivi con parole tue cosa vuoi in evidenza e cosa no, per esempio «titoli italiani di Piazza Affari, banche e BCE; niente criptovalute». Claude ne tiene conto negli specchietti.
- **Fonti**: per ognuna nome, lingua e stato dell'ultima lettura (quante notizie, oppure l'errore). Una fonte si spegne senza toglierla, si rinomina o si toglie.
- **Aggiungi una fonte**: scrivi l'indirizzo del feed RSS o Atom, o anche solo quello del sito (`www.ilpost.it`), e premi **Prova e aggiungi**. Skipper lo legge subito: entra solo se funziona. Con l'indirizzo di un sito Skipper cerca i feed che il sito dichiara (o quelli nei posti soliti, come `/feed` e `/rss`): se ce n'è uno lo aggiunge, se sono di più li elenca in «Questo sito ha questi feed» con **Aggiungi** su ognuno.

Per seguire un argomento che nessuna testata copre da sola, usa come fonte una **ricerca di Google News**:

```
https://news.google.com/rss/search?q=Laravel+when:1d&hl=it&gl=IT&ceid=IT:it
```

`q=` sono le parole da cercare (`when:1d` limita all'ultimo giorno), `hl` e `gl` lingua e paese. Funziona per un lettore personale, ma Google non la documenta e potrebbe cambiarla. I link di Google News passano da Google, quindi **Riassumi in italiano** su quelle notizie usa solo l'abstract.

Skipper legge le fonti solo da indirizzi pubblici: un feed su un indirizzo interno (localhost, rete privata) viene rifiutato.

## Leggere le notizie

Le notizie si aggiornano quando apri la pagina, ogni 15 minuti mentre la guardi e con **Aggiorna**. Una fonte letta meno di 10 minuti fa non viene riletta (con **Aggiorna**, meno di un minuto fa). A pagina chiusa Skipper legge le fonti ogni 30 minuti, finché è aperto (anche solo nella barra dei menu); si spegne in [Impostazioni delle Notizie](#impostazioni-delle-notizie).

Accanto a **Notizie**, nella barra laterale, un numero azzurro dice quante notizie sono arrivate da quando hai aperto la pagina l'ultima volta (nella barra stretta, un pallino). Sparisce quando apri Notizie. Se ne arrivano mentre la stai guardando, sopra l'elenco compare **N nuove · mostra**, invece di cambiare l'elenco sotto gli occhi.

Titoli e abstract restano **nella lingua originale**. In italiano c'è solo quello che scrive Claude.

Ogni notizia ha il pallino azzurro se è da leggere, la testata, l'ora e due righe di abstract. La stessa notizia uscita su più testate compare una volta sola, con **anche su…** e le altre testate.

- **Clic**: apre l'articolo nel [lettore](#il-lettore), a destra, e segna la notizia come letta.
- **⌘clic**: apre l'articolo nel browser.
- **↑** e **↓**, con il fuoco sull'elenco: la notizia precedente o successiva nel lettore.
- **☆** la salva; **✨** la apre nel lettore con il riassunto in italiano (vedi sotto).
- **Tasto destro**: **Leggi qui**, **Apri nel browser**, **Riassumi in italiano**, **Chiedi all'Assistente…**, **Segna come letta** (o **da leggere**), **Salva** (o **Togli dalle salvate**), **Copia il link**.

Sopra l'elenco ci sono la **ricerca** (tutte le parole, in titolo, abstract e testata), il filtro **Tutte · Da leggere · Salvate**, **Segna lette**, che segna come lette tutte le notizie mostrate, e l'ordine: **Più recenti** o [**Per rilevanza**](#per-rilevanza). Poi tre filtri, che si sommano:

- il **periodo**: **Sempre**, **Oggi**, **Da ieri** o **Ultimi 7 giorni**, contati dalla mezzanotte;
- la **testata**: una sola delle fonti della categoria, con quante notizie ha. Il menu ha una ricerca: scrivi parte del nome, ↑ e ↓ per scegliere, Invio per confermare;
- **In evidenza**, con l'Assistente acceso: solo le notizie che Claude ha giudicato da non perdere o interessanti (vedi [Per rilevanza](#per-rilevanza)).

Un filtro attivo ha il bordo azzurro. Periodo e **In evidenza** restano quando cambi categoria; la testata no. Se con i filtri non resta niente, **Togli i filtri** li spegne tutti.

Se una fonte non risponde, un avviso giallo sopra l'elenco dice quale e perché, e la linguetta della categoria ha un triangolo; il resto della categoria si legge lo stesso.

La prima volta che una fonte viene letta, le notizie più vecchie di un giorno arrivano già segnate come lette, per non partire con centinaia di notizie da leggere. Le notizie restano **30 giorni**; quelle salvate restano finché non le togli dalle salvate.

## Il lettore

![Il lettore: a destra il testo dell'articolo ripulito da Claude, sopra il riassunto in italiano](img/notizie-lettore.jpg)

Il lettore mostra il testo dell'articolo dentro Skipper: Skipper scarica la pagina e tiene solo l'articolo, con paragrafi, titoletti ed elenchi. Lo trova come la modalità lettura dei browser, e prima toglie menu, pubblicità, commenti, avvisi sui cookie, inviti alla newsletter e pulsanti per condividere. In alto ci sono titolo, testata e ora; in fondo **Leggi sul sito**. Le immagini non vengono caricate: per vederle apri l'articolo nel browser.

I pulsanti in alto:

- **Ripulisci** (con l'Assistente acceso): vedi [Ripulisci con Claude](#ripulisci-con-claude);
- **Riassumi in italiano** (vedi [sotto](#riassumi-in-italiano));
- **☆** salva la notizia;
- **Chiedi all'Assistente** apre la chat con la domanda già cominciata («A proposito della notizia «…»: »), da completare e inviare tu;
- **Apri nel browser**;
- **⤢** mette il lettore a tutta pagina (vedi sotto);
- **✕** chiude il lettore e torna agli specchietti.

### Leggere comodi

- **A** piccola e **A** grande rimpiccioliscono e ingrandiscono il testo, dall'85% al 150%: crescono insieme titoli, elenchi, tabelle e il riassunto di Claude, e le righe vanno a capo nella larghezza del pannello.
- La freccia accanto apre il menu con **Dimensione normale**, il **carattere** (normale o **con grazie**, come su un giornale) e la **larghezza della colonna**: stretta, media o larga, cioè fin dove arrivano le righe prima di andare a capo. Nel pannello alla misura normale il testo occupa già tutto lo spazio e le tre larghezze sono uguali: le voci che non cambierebbero niente sono grigie, con la nota «Si vede a tutta pagina». Si distinguono a tutta pagina o allargando il pannello.
- Le scelte valgono anche per gli [specchietti](#specchietti-di-claude) e restano sul Mac.
- Accanto a testata e ora c'è il **tempo di lettura** (circa 200 parole al minuto); mentre scorri, una sottile barra azzurra sotto i pulsanti dice quanto hai letto.
- **⤢** (anche negli specchietti) nasconde l'elenco e lascia l'articolo o lo specchietto a tutta pagina; **Esc** o lo stesso pulsante tornano all'elenco accanto. Chiudendo il lettore a tutta pagina compaiono gli specchietti, sempre a tutta pagina. In un pannello stretto il pulsante non c'è: il lettore prende già tutto lo spazio.

Se la pagina è a pagamento, è un rimando (come i link di Google News) o non si legge, il lettore lo dice e mostra l'abstract del feed, con **Apri nel browser**.

Con il lettore aperto e **Manda la schermata** attivo nella [chat](104-assistente.md#chat), l'Assistente riceve anche il testo dell'articolo: puoi chiedere «spiegami questo articolo» senza copiarlo.

In un pannello stretto il lettore prende il posto dell'elenco; **← Notizie** torna all'elenco.

### Ripulisci con Claude

Su alcuni siti nel testo restano righe che non c'entrano con la notizia: la biografia dell'autore, le domande suggerite dall'intelligenza artificiale della testata, una pubblicità scritta come un paragrafo. **Ripulisci** chiede a Claude quali parti del testo non fanno parte dell'articolo e le toglie.

- Claude non riscrive niente: indica solo i paragrafi da togliere, e quello che resta è il testo della pagina, parola per parola. Nel dubbio un paragrafo resta. Se Claude volesse togliere quasi tutto il testo (più del 60%), Skipper lo tiene com'è.
- Sopra il testo compare «Ripulito da Claude · N blocchi tolti». **Mostra il testo completo** rimette tutto, **Mostra il testo ripulito** torna alla versione pulita.
- L'articolo ripulito resta salvato su questo Mac per 30 giorni: riaperto, è già pulito. Se nel frattempo la testata lo ha aggiornato, torna intero.
- **Riassumi in italiano** e la chat ricevono il testo ripulito.

Di serie la pulizia parte solo con il pulsante. In [Impostazioni delle Notizie](#impostazioni-delle-notizie) puoi sceglierla **sempre, quando apri un articolo**: parte dopo un secondo (passando di notizia in notizia con ↑ e ↓ non parte per ognuna), e mentre Claude lavora leggi già il testo, che poi si aggiorna da solo.

## Specchietti di Claude

Il pulsante del pannello, in alto a destra, apre gli **Specchietti** a destra (o li mostra chiudendo il lettore), che si allarga trascinandone il bordo. Scegli il periodo (**24 ore** o **7 giorni**) e premi **Riassumi**: Claude legge titoli e abstract delle notizie della categoria (al massimo 150, le più recenti) e scrive uno specchietto in italiano:

- **In evidenza**: le 3–5 notizie più importanti per quello che hai scritto in **Cosa ti interessa**;
- poi le altre, raggruppate per tema;
- ogni notizia con il link alla fonte, e i titoli inglesi tradotti.

Claude usa solo quello che dicono titoli e abstract, senza aggiungere cifre o fatti suoi, e dice quando gli abstract sono troppo scarni. Lo specchietto viene salvato: sotto c'è l'elenco dei precedenti (gli ultimi 30 per categoria), da rileggere, copiare o eliminare.

In un pannello stretto (per esempio con le Notizie affiancate) lo specchietto prende il posto dell'elenco; lo stesso pulsante torna all'elenco.

Dimensione del testo, carattere e larghezza sono quelli del lettore (vedi [Leggere comodi](#leggere-comodi)), e **⤢** mette lo specchietto a tutta pagina.

Gli specchietti, come **Riassumi in italiano**, usano il Claude Code del Mac, come l'[Assistente](104-assistente.md#requisiti), e partono solo quando li chiedi: nessun riassunto automatico.

## Per rilevanza

Con **Per rilevanza** Claude legge titoli e abstract delle notizie delle ultime 48 ore e dà a ognuna un punteggio secondo quello che hai scritto in **Cosa ti interessa**: da non perdere, interessante, normale, fuori dai tuoi interessi.

L'elenco resta diviso per giorno, con un'intestazione per ognuno (**Oggi**, **Ieri**, poi la data), e i giorni restano dal più recente. Dentro ogni giorno le notizie vanno in ordine di punteggio, e a parità di punteggio dalla più recente. Così una notizia normale di ieri non passa davanti a una di oggi.

- Una **fiamma viola** segna le notizie da non perdere, una più chiara quelle interessanti.
- Le notizie fuori dai tuoi interessi vanno in fondo al loro giorno, con la nota «fuori dai tuoi interessi» sotto il titolo. Come le altre, appaiono attenuate solo quando le hai lette.
- In **Da leggere** quelle fuori dai tuoi interessi non compaiono, e non contano nei numeri accanto alle categorie e a Notizie nella barra laterale. Restano in **Tutte**.

Claude valuta solo le notizie che non ha ancora visto, al massimo 150 per volta. Con l'elenco **Per rilevanza** valuta da solo anche quelle che arrivano mentre la pagina è aperta, senza chiedere niente. Se qualcosa va storto lo dice una volta e si ferma, e sopra l'elenco resta **N notizie da valutare** per riprovare.

L'ordine scelto vale per tutte le categorie e resta quando passi dall'una all'altra:

- in una categoria con **Cosa ti interessa**, aprendola Claude valuta da solo le notizie che non ha ancora visto;
- in una categoria senza, Claude non ha un criterio: sopra l'elenco un avviso lo dice, con **Scrivi cosa ti interessa**, e le notizie restano in ordine di data;
- in «Tutte» Claude valuta le categorie che hanno **Cosa ti interessa**; le notizie delle altre restano senza punteggio, in fondo al loro giorno.

**In evidenza** mostra solo le notizie con la fiamma, in qualunque ordine. Con l'Assistente spento il menu dell'ordine non c'è e l'elenco è sempre per data. Cambiando gli interessi di una categoria i punteggi si azzerano.

Anche la [Home](01-introduzione.md#home) e lo [specchietto del mattino](#specchietto-del-mattino) usano i punteggi.

## Riassumi in italiano

Su una notizia, **✨**, **Riassumi in italiano** (tasto destro) o lo stesso pulsante nel lettore passano a Claude il testo dell'articolo, che lo riassume in italiano in 5–8 righe. Il riassunto compare nel lettore, in un riquadro sopra il testo; **Ferma** lo interrompe.

- Il lettore torna in cima e il riquadro si illumina un momento, anche se eri sceso nel testo.
- Se scorri giù mentre Claude scrive, o dopo, in alto compare **↑ Riassunto**, che riporta al riquadro.
- Nel riquadro, **Copia** copia il riassunto e **✕** lo toglie.
- Il riassunto resta legato all'articolo finché Skipper è aperto: tornando sulla notizia lo ritrovi, senza chiederlo di nuovo a Claude. Se la pagina è a pagamento o non ha testo (o il link è di Google News), Claude riassume l'abstract del feed e lo dice.

Per farti spiegare una notizia o collegarla ad altre c'è **Chiedi all'Assistente…** (tasto destro o nel lettore): la [chat](104-assistente.md#chat) si apre con la domanda cominciata, e l'Assistente legge anche le altre notizie (vedi sotto).

## Specchietto del mattino

Lo specchietto del mattino lo prepara Claude da solo, ogni giorno all'ora che scegli. Prende le ultime 24 ore di ognuna delle categorie scelte, prima le valuta [per rilevanza](#per-rilevanza) (se hanno **Cosa ti interessa**) e salva uno specchietto per categoria, con il sole ☀ nella cronologia. Quando è pronto arriva una notifica e, nella finestra, una scheda con **Apri** che porta allo specchietto.

Si accende in [Impostazioni delle Notizie](#impostazioni-delle-notizie). Funziona con Skipper aperto, anche solo nella barra dei menu. Se il Mac dormiva all'ora scelta, lo prepara al risveglio entro sei ore; altrimenti salta il giorno. Una volta al giorno: se non riesce, la notifica dice perché e riprova il giorno dopo. Usa l'[Assistente](104-assistente.md#requisiti): se lo spegni, si ferma anche lo specchietto.

## Impostazioni delle Notizie

Dal menu **⋯ → Impostazioni delle Notizie…**:

- **Leggi le fonti anche a pagina chiusa** (acceso di serie): ogni 30 minuti, per il numero nella barra laterale e la Home.
- **Specchietto del mattino**: l'ora, «solo dal lunedì al venerdì» e le categorie, uno specchietto per ognuna.
- **Ripulisci gli articoli con Claude**: **a richiesta**, con il pulsante del lettore (di serie), oppure **sempre, quando apri un articolo**. Vedi [Ripulisci con Claude](#ripulisci-con-claude).

Le impostazioni restano su questo Mac e passano al nuovo Mac con il backup.

## Esportare e importare

Dal menu **⋯**:

- **Esporta le categorie…** salva in un file `.skipper-news.json` le categorie con fonti e interessi (non le notizie né gli specchietti);
- **Importa categorie…** le aggiunge da un file. Una categoria con lo stesso nome di una che hai già riceve solo le fonti che le mancano (e gli interessi, se i suoi sono vuoti).

## Con l'Assistente, Claude Code e le dashboard

Le stesse notizie si leggono anche fuori dalla pagina, con lo strumento `news_read` (e `news_categories`, che elenca le categorie con gli interessi). Leggono soltanto: le categorie e le fonti le scegli tu, qui.

- Nella [chat dell'Assistente](104-assistente.md#chat): «riassumimi le notizie AI di oggi», «c'è qualcosa sulla BCE questa settimana?».
- Nella [Home](01-introduzione.md#home), la scheda **Notizie** mostra le prime cinque da leggere (le più rilevanti prima), quante sono le nuove e **Specchietto di oggi**. Un clic su una notizia la apre nel lettore.
- Nel [Claude Code del Mac](103-agenti.md#accesso-da-claude-code), con l'accesso attivo: «con Skipper, cosa c'è di nuovo su Laravel?». Gli agenti sui server dei clienti non le vedono.
- In una [dashboard personale](11-multi-cliente.md#dashboard-personali): «aggiungi un box con le ultime notizie di Finanza e mercati». Il box si aggiorna da solo, senza Claude.
