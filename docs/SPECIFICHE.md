# LumiFi — decisioni v1

Documento completo: https://claude.ai/artifact/4WvWnvA5RzssZS9q2HCbo4 (aggiornato 19/11/2026)
Repository: https://github.com/hydese/LumiFI (pubblico, GPL v3)
Proposte di interfaccia: https://claude.ai/artifact/QFMyBe8ADRjPBmhuPZGjZj

## FATTO (02/12, 5 commit su main, non buildato) — revamp Copertina + fix
- Casuale come Spotify (Riproduci segue il casuale; pill Casuale accesa e interruttore; clic su brano non spegne il casuale); brani Spotify che non si aprono saltati (max 10); a fine lista continua sempre (liked per Spotify, file per il PC); Connect: i tasti vanno a un altro dispositivo solo se suona o se ci hai mandato tu la musica (connect::in_charge).
- Inter incluso (assets/fonts, OFL, ridotto a latino/greco/cirillico, 1,2 MB): Inter per i testi, Inter Display per i titoli.
- Tolti album/artisti del PC, playlist LumiFi e Preferiti locali (cuore solo per Spotify); barra laterale nuova (sidebar.rs) con riquadro capo "Playlist Spotify" (mosaico, n playlist · n cartelle) + FISSATE con copertine + SUL COMPUTER (Brani, cartelle).
- Revamp: glow della copertina dietro la finestra (glow.rs, una volta per brano), header trasparente, player pillola sospesa, coda arrotondata, righe 56 px senza intestazioni, header playlist 184 px con ombra e titolo 56, schede più arrotondate, "Buonasera, Leo".
- Playlist per ultimo ascolto (recently-played di Spotify + note_played di LumiFi), campo "Cerca tra le playlist", le tue playlist nella ricerca, ricerca più veloce (180 ms, dettagli in parallelo, cache).
- Versione ancora 0.9.0-beta: al "builda" decidere 0.9.1 o 0.10 e scrivere releases.json.

## Per la prossima (Beta 0.10?) — prove di Leo sulla 0.9 (02/12 mattina, "non fare niente", arriva anche il revamp)
- Funzionano molto bene: Spotify Connect, temi della libreria.
- Computer: togliere l'indicizzazione per album e artisti dei file del PC (sono mp3 scaricati senza metadati buoni): basta la lista Brani.
- Togliere le playlist LumiFi e i Preferiti locali: i preferiti sono quelli del servizio principale scelto (Spotify per Leo, Apple Music per un altro…). Troppa roba nella barra laterale.
- Playlist Spotify in ordine casuale → ordinarle per ultimo ascolto (verificare se Spotify dà l'informazione: probabile da servizi interni tipo recently-played / vista "Recenti" della libreria).
- Barra di ricerca dentro la pagina Playlist Spotify (filtra le playlist).
- Ricerca lenta in generale: velocizzare.
- Ricerca: le MIE playlist devono uscire (es. "emo rock").
- Revamp visuale della libreria: SCELTA la direzione B "Copertina" (02/12, canvas https://claude.ai/artifact/UM5qc9ZVQKbRKB7Dyq6f7y, artboard B · Copertina — Home/Playlist): niente righe divisorie; sfondo colorato dalla copertina in riproduzione (copertina rimpicciolita e sfocata UNA volta per brano in background, disegnata come immagine, dissolvenza 200 ms: niente lag); barra laterale solo testo con le playlist fissate come quadratini con la copertina (non pallini); liste dei brani ariose senza colonne; player = pillola semitrasparente che galleggia in basso; deve seguire i temi. Leo vuole vedere la versione aggiornata prima di iniziare.
- BUG: il tasto Casuale non si accende al clic (come Spotify) e la riproduzione si ferma dopo il brano: non crea la coda.

## Beta 0.9 — "super ultra beta 9", tutto insieme (decisioni di Leo 02/12)
- Telecomando dell'app Spotify per gli account senza chiave (con AVVISO) + Spotify Connect in entrambe le direzioni (LumiFi dispositivo nell'app del telefono; pulsante dispositivi in LumiFi per comandare casse/telefono/TV).
- Impostazioni: a sinistra va bene per ora. Playlist per cartella: anche per le sottocartelle.
- HOME come Spotify: sezioni che Spotify dà all'account (Fatti per te, recenti, consigliati, nuove uscite) + "Le tue playlist"; SOTTO: "Dal computer" e le playlist LumiFi. La libreria si apre sulla Home.
- Barra laterale: in cima Home, Brani che ti piacciono, Cerca (Spotify); poi "Playlist Spotify" = cartella (pagina con tutte le playlist in griglia, cartelle di Spotify ricreate) + SOLO le playlist fissate (clic destro › Fissa nella barra laterale), riordinabili trascinandole; poi i file del PC (Sul computer) e le playlist LumiFi sotto. Album e artisti Spotify vanno dentro la Home.
- Gestione playlist Spotify: TUTTO (crea, rinomina, elimina, aggiungi brani da clic destro e trascinando, togli, riordina, descrizione, copertina, pubblica/privata). I file del computer non vanno nelle playlist Spotify (solo in quelle LumiFi).
- Più: temi della libreria, skin non rettangolari, finestra novità con testo a capo, ricerca Spotify completa.
- Riferimento tecnico: Sonora (github.com/sonorahq/sonora, GPL-3.0-or-later, Rust+GPUI): crates/spotify/src/APIS.md elenca gli endpoint interni (casita home, searchview, list_read_service GetLists, playlist/v2 changes, rootlist changes, connect-state, dealer, player command). Si possono riusare le loro definizioni prost con attribuzione.

## Spotify: account che non suonano (28/11 sera)
- Con la 0.8.3 Leo suona; il suo amico Giulio (Premium, piano Family/Duo come Leo) vede libreria e playlist ma nessun brano parte. Registro: "error audio key 0 1" su ogni brano = Spotify rifiuta la chiave audio a quell'account. Problema noto di librespot (librespot-org/librespot#1649), da parte di Spotify, ancora aperto: colpisce soprattutto gli account creati da fine 2024 in poi, con qualsiasi client basato su librespot (Music Assistant, ncspot, spotatui…). Non si risolve da LumiFi.
- Fatto (commit, senza build): chiave chiesta 3 volte, poi messaggio chiaro invece del rumore non decifrato.
- Idea da proporre a Leo per questi account: LumiFi come telecomando dell'app Spotify ufficiale (Spotify Connect: libreria e comandi in LumiFi, l'audio esce dall'app Spotify, quindi senza EQ di LumiFi). Da decidere.

## Da correggere nella prossima (segnalato da Leo 28/11, sera)
- Finestra "È disponibile LumiFi …": le righe delle novità non vanno a capo ed escono dal riquadro (si vedono sopra le impostazioni, fino al bordo della finestra). Le note devono andare a capo dentro il riquadro (anche nella finestra Novità).

## Beta 0.8.2–0.8.3 (28/11) — accesso a Spotify
- 0.8.2: OAuth fatto da noi (oauth.rs, PKCE, server su 127.0.0.1:5588 che accetta più collegamenti, annullabile, 10 min), fasi visibili, registro lumifi.log in data_dir (anche i crash, logfile.rs), pulsante Registro in Impostazioni › Servizi.
- Prova di Leo: il browser mostrava "Fatto!", poi fermo su "Controllo dell'account…" e poi "Spotify non risponde": il Web API rispondeva 429 (quota del client id di Spotify desktop condivisa e sempre esaurita).
- 0.8.3: NIENTE Web API. Tutto dai servizi interni della sessione librespot (internal.rs): account/Premium dagli attributi della sessione, collection v2 (set "collection" = brani + album salvati, set "artist" = artisti seguiti; protobuf scritto a mano), rootlist + Playlist::get, extended-metadata TRACK_V4 a gruppi da 200, Album/Artist::get, ricerca con context-resolve "spotify:search:…" (solo brani; album e artisti ricavati dai brani), cuore con collection v2 write. librespot-core 0.8.0 patchato in patches/ (niente exit(1) con account gratuito). Non provato dal vivo.

## Beta 0.8.1 (28/11) — installer
- Leo (arrabbiato): voleva l'INSTALLER come LumiPDF, non l'exe portable. Fatto: NSIS in packaging/windows/lumifi.nsi (per utente, %LOCALAPPDATA%\Programs\LumiFi, menu Start + desktop, App installate, /S silenzioso, /RUN riavvia), icona packaging/windows/lumifi.ico incorporata nell'exe (winresource, build.rs). Le release pubblicano SOLO LumiFi-Setup-windows-x64.exe + .sha256. L'aggiornamento scarica l'installer e lo avvia in silenzio alla chiusura; solo le copie installate (uninstall.exe accanto all'exe) si aggiornano, le altre aprono la pagina di download. Il canale degli aggiornamenti è la lista delle release GitHub (niente release "updates" con beta.json/stable.json come LumiPDF: proposto, da fare se Leo lo vuole).

## Beta 0.8 (28/11) — Spotify + aggiornamenti automatici
- Decisioni di Leo (28/11): la 0.8 è Spotify ("così posso veramente iniziare a usare l'app"); temi della libreria spostati alla versione dopo; Spotify Connect dopo. Da ora le versioni si chiamano "Beta 0.8", "Beta 0.9"… (anche Beta 0.12 va bene); la release vera è solo la 1.0. Build su GitHub SOLO quando Leo lo dice (tag `v0.8.0-beta` → workflow Release → pre-release con LumiFi-windows-x64.zip + .sha256). Aggiornamenti automatici come LumiPDF ma senza "gate" (sblocco beta) e senza chiave di firma: Automaticamente / Chiedimi prima. Mac: aspettare la 0.10.
- Spotify è il PRINCIPALE: quando si apre la libreria parte da Spotify (Brani che ti piacciono), il computer è secondario ("SUL COMPUTER" sotto SPOTIFY nella barra laterale). Anche gli amici di Leo useranno i loro account Premium → ognuno fa il suo accesso (niente app sviluppatore: limite 5 utenti da feb 2026).
- Come funziona: accesso OAuth nel browser con il client id di Spotify desktop (come `librespot --enable-oauth`, l'unico che dopo il cambio di agosto 2026 funziona per la riproduzione), redirect 127.0.0.1:5588; credenziali riusabili salvate in data_dir/spotify (credentials.json, oauth.json). Premium controllato con /v1/me PRIMA di aprire la sessione (librespot chiude il programma con account gratuiti). Brani = percorsi `spotify:track:<id>` ovunque (coda, sessione, playlist); il motore ha un "RemoteOpener" (lumifi_engine::set_remote_opener) e decodifica l'Ogg Vorbis 320 come un file → EQ, spettro, gapless, ReplayGain (dai dati di loudness di Spotify). Il brano si apre in background (stream::prepare) e poi parte; il successivo si apre in anticipo per il gapless. Cache audio 2 GB, copertine in cache_dir/spotify-covers. Libreria dal Web API (liked, playlist, album salvati, artisti seguiti, ricerca, cuore) salvata in spotify/library.json; risincronizzazione ogni 20 min; riprova a collegarsi ogni minuto se offline.
- Build della release: da qui i tag non si possono spingere (proxy) → il workflow Release parte anche con un commit su main che ha [release] nel messaggio e crea lui il tag dalla versione in Cargo.toml. Beta 0.8 pubblicata il 28/11 (pre-release v0.8.0-beta, LumiFi-windows-x64.zip 9,9 MB + .sha256). Corretto un test delle playlist che falliva solo su Windows.
- vergen bloccato a 9.0.6 nel Cargo.lock (con 9.1 il build di librespot-core non compila).
- Non provato davvero: qui la rete verso Spotify è bloccata. Provato con dati finti: pagine, barra laterale, impostazioni, errori, flusso di accesso fino al callback.
- Da verificare con Leo: accesso, riproduzione, gapless tra brani Spotify, seek (riapre lo stream), se gli ascolti compaiono in "Ascoltati di recente"/Wrapped, aggiornamento automatico dalla beta 0.8 alla successiva.

## v0.9.0-beta (02/12) — "super ultra beta 9", buildata
- Home come Spotify (casita + carte da extended metadata), barra laterale nuova (Home/Brani/Cerca, Playlist Spotify con cartelle, solo fissate e trascinabili, Sul computer con sottocartelle, Playlist LumiFi), libreria apre sulla Home.
- Gestione playlist Spotify completa (playlist4 ListChanges, copertina via image-upload), ricerca searchview v3.
- Spotify Connect in due sensi (dealer + connect-state, worker in spotify/connect.rs); account con chiave negata → avviso e riproduzione tramite l'app Spotify (Connect).
- Temi libreria (themes.rs: 7 pronti, accento dalla tavolozza, .lumitheme, contrasto WCAG) e skin con "shape" (ellipse, polygon, mask PNG; su Windows SetWindowRgn).
- Da provare su Windows: forme delle skin, Connect col telefono, upload copertina, riordino playlist.

## v0.7.1 (28/11) — editor delle skin
- Leo: "non ci doveva essere un skin editor" (non era stato promesso, ma lo vuole) → fatto. Peso: nessuna libreria nuova a parte resvg (già dentro gpui) per l'anteprima; zero costo quando l'editor è chiuso.
- skin_doc.rs: il documento come JSON (niente si perde), campi per tipo, x/y/w/h virtuali, elementi nuovi, calamita (bordi e centri), anteprima preview.png disegnata in SVG e resa con resvg (testo con i font veri, copertina del brano in riproduzione), export zip. skin_editor.rs: finestra con barra LumiFi; elementi a sinistra (in alto = davanti; su/giù, duplica, elimina, + Aggiungi), skin al centro (trascina, maniglia per ridimensionare, guide rosa, Alt senza calamita, frecce 1/Maiusc 10, A riposo / Col mouse sopra), impostazioni a destra (numeri con −/+, colori con tavolozza Lumi, scelte, interruttori, immagini copiate nella skin); Ctrl+Z/Y/D, Canc; immagini e font trascinabili; ogni modifica salvata subito e "Anteprima sul mini player" (modalità creatore sulla cartella, restituita alla chiusura); "Usa questa skin" (installa e seleziona) ed "Esporta .lumiskin…". Nuove skin in Documenti\LumiFi Skin\<nome>. In Impostazioni: "Crea nuova skin", "Modifica" per ogni skin, "Apri nell'editor" in modalità creatore.
- Correzioni: tornare alla libreria dal mini player con la coda aperta chiudeva LumiFi (la coda si chiudeva prima dell'apertura della libreria → nessun player → quit; ora dopo, e il controllo di uscita è rimandato). Coda della striscia: posizione e larghezza impostate in pixel di sistema sul bordo visibile della striscia (set_frame con DWM), ricontrollata dopo l'apertura.

## v0.7.0 (28/11) — skin, prima parte della 0.7
- Prove di Leo sulla 0.6.1: leggerissimo ("non pesa quasi niente"), quasi tutto ok. Corretti: tempo della striscia più a sinistra; titolo che scorre come un nastro continuo (una volta a inizio brano, sempre col mouse sopra, finisce dove parte); impostazioni aperte dal mini player → chiudendo la libreria si torna al mini player (anche con la chiusura di sistema); × per chiudere LumiFi (striscia sempre, quadrato e 50% col mouse); EQ: il doppio clic toglie solo al 2° clic esatto (il 3° afferra il filtro nuovo); spettro più fluido (30 ms, salita morbida, contorno curvo); coda della libreria: testo fino al bordo, pulsanti sopra la riga solo col mouse, icona in riproduzione più grande.
- Skin (decisione di Leo 28/11): striscia e quadrato restano i player di LumiFi, scritti nel codice e predefiniti; la skin è un'aggiunta che li sostituisce quando scelta, e se non si carica torna il player di LumiFi.
- Fatto: skin.rs (formato 1, controllo con errori in italiano e "forse …?", limiti zip, installazione sicura), skin_view.rs (disegno: cover, testi con scorrimento, tempi, barre con immagini/pallina, pulsanti con stati e immagini hover/premuto/acceso, immagini, rettangoli, spettro), galleria in Impostazioni › Aspetto (Nessuna skin, skin installate con anteprima, Rimuovi, Installa skin…, skin d'esempio, apri cartella, modalità creatore), installazione trascinando il .lumiskin su libreria o mini player, voce della skin nel menu del tasto destro, skin d'esempio in crates/app/skins/esempio, documentazione docs/SKINS.md.
- Restano per la 0.7: temi della libreria (pronti + accento + .lumitheme); forme non rettangolari delle skin; doppio clic sul file dopo l'installer.

## Roadmap verso la 1.0 (13/12, decisa da Leo; sostituisce quella del 28/11 qui sotto)
Fatto fino alla 0.15.4: motore (gapless, crossfade, EQ, ReplayGain), libreria con colore della copertina, temi e accento, striscia e skin con editor, Spotify (playlist, ricerca, Connect, Soloist), Jam, inglese, Windows (installer, aggiornamento automatico, pulsanti nella barra), Mac (dmg, aggiornamento automatico, tasti multimediali; provato da Leo, tutto va).
- 0.16 Pulizia (in corso): bug della libreria e della ricerca (elenco di Leo), pausa da sola andando avanti nel brano (Spotify), una sola copia di LumiFi, bianco della copertina come gli altri colori + alone dell'accento intorno al play, zoom dell'interfaccia, scorrimento con la rotella premuta.
- 0.17 Musica sul computer: modifica tag e copertine, associazioni mp3/flac su Windows, giro completo dell'editor delle skin.
- 0.18 Extra Mac: Isola sulla tacca, icona nella barra dei menu, tap Homebrew `hydese/lumifi` (`brew install --cask lumifi`, aggiornato dalla release; il dmg resta).
- 0.19 Altri servizi: Last.fm, Apple Music (Mac), YouTube Music, SoundCloud (serve Artist Pro di Leo).
- 0.20 Jam completa: brani tra servizi diversi, prova vera con un amico.
- Versione candidata (solo correzioni, 1–2 settimane d'uso) → 1.0.
- Scartati: timer per dormire, testi sincronizzati a tap, Wrapped personale. Niente firma per ora (Mac: "Apri comunque"). Da decidere prima della 1.0: nome della famiglia "Lumi".

## Roadmap vecchia (28/11, superata) — decisa da Leo: TUTTO prima della 1.0, skin subito, Spotify presto perché è la parte principale
- 0.6.x Stabilità: prove di Leo sulla 0.6.1 e correzioni (in parallelo, ogni commit corregge e avanza).
- 0.7 Skin e temi: formato .lumiskin, striscia e quadrato riscritti come skin incluse, modalità creatore (ricarica dal vivo, errori chiari), galleria in Impostazioni, installazione trascinando il file o "Installa skin…" (doppio clic dopo l'installer); temi della libreria pronti + accento + file .lumitheme.
- 0.8 Spotify (FATTA come Beta 0.8; temi della libreria spostati dopo): login Premium (librespot), playlist, brani che ti piacciono, riproduzione nel nostro motore, coda unica col nostro shuffle, ricerca unica; poi LumiFi come dispositivo Spotify Connect. Verificare che gli ascolti contino su Spotify (Wrapped).
- 0.9 Lingua e funzioni locali: inglese, timer per dormire, testi sincronizzati a tap (.lrc), modifica tag e copertine, comandi nella miniatura di Windows, crossfade.
- 0.10 Mac e distribuzione: prove sul Mac, Isola sulla tacca, icona nella barra dei menu, Avvia-LumiFi.command; installer Windows, DMG, associazioni file, firma.
- 0.11 Altri servizi: YouTube Music, SoundCloud (serve Artist Pro di Leo), Apple Music (su Mac), Last.fm.
- 0.12 Jam: server Cloudflare, sincronizzazione, pannello Jam, brani tra servizi diversi.
- 0.13 Release candidate (solo correzioni, 1–2 settimane d'uso) → 1.0.
- TOLTO (28/11): Wrapped personale — conta quello di Spotify.
- LumiBT e launcher restano programmi separati, fuori dalla 1.0 di LumiFi.

## v0.6.1 (27/11) — correzioni dopo la prima prova di Leo
- Leo (27/11): LumiFi a 28% di CPU e 650 MB con la sola libreria aperta mentre suona, "inutilizzabile, lagga". Cause trovate (misurate con perf su una libreria finta di 900 brani):
  - ogni cambio di Playback ridisegna TUTTA la finestra: era 4 volte al secondo → ora 1 volta al secondo (4 solo con i testi sincronizzati in vista, `set_fine_clock`);
  - pagine playlist/cartella disegnavano tutte le righe (900 righe = 100% CPU, 780 MB): ora uniform_list (`track_list`), intestazione fissa;
  - copertina del brano in riproduzione: ridotta a 800 px e tolta dalla cache di gpui al cambio brano (`set_now` → `remove_asset`);
  - shuffle a fine coda: `top_up` faceva un confronto O(n²) ogni 50 ms quando tutta la libreria era già in coda; ora HashSet e non ricerca di nuovo;
  - striscia: il titolo che scorre ridisegnava a 60 fps per sempre; ora scorre una volta a inizio brano e quando il mouse è sopra.
  - Solo Linux (sviluppo): font di sistema mancante = un errore per ogni testo; ora sceglie un font installato.
- Lista di Leo applicata: tempo nella striscia (clic = tempo mancante); EQ come FL Studio (punti trascinabili anche in Semplice, rotella = Q, doppio clic aggiunge/toglie, spettro dal vivo dietro la curva, solo a finestra aperta); preset "Piatto" → "Default"; finestra EQ 800×772 senza scroll; coda della striscia ferma e centrata sul bordo visibile (Windows: DWM extended frame bounds), frecce ▽ (apre, angolo in basso a destra) e △ (chiude, nella coda), "Svuota" accanto al conteggio, tolta l'icona coda tra quelle sopra il titolo; quadrato: riga del volume di nuovo intera; menu del tasto destro sullo schermo giusto (tutte le finestre aprono col display_id dello schermo, gpui su Windows altrimenti apre una finestra grande sullo schermo principale).
- Corretto anche: trascinando un brano verso il basso nella coda finiva una riga sotto.

## v0.6 (commit c97f67a, versione 0.6.0) — fatta, provata da Leo il 27/11
- Fatta TUTTA la lista qui sotto ("Lista per v0.6"). Scelte fatte senza Leo: controllo aggiornamenti disattivabile come LumiPDF; tutto in questa versione, EQ avanzato e AutoEq compresi.
- Playlist per cartella: una per ogni cartella aggiunta in Impostazioni › Libreria (sezione CARTELLE nella barra laterale), sola lettura. Se Leo intendeva le sottocartelle, si cambia.
- Modalità esclusiva: interruttore spento con "In arrivo" (cpal 0.18 non ha WASAPI esclusivo); il campo `exclusive` nelle impostazioni è già pronto.
- Coda della striscia = seconda finestra (popup) che segue la striscia; su Windows angoli dritti.
- Da provare su Windows: coda agganciata che segue la striscia trascinata, trascinamento della copertina (sposta) vs clic (libreria), finestra EQ con barra LumiFi, rotella 2%, import AutoEq dal selettore file, riordino coda.
- Ancora da decidere (ricordarlo a Leo): impostazioni centrate come LumiPDF oppure a sinistra.

## Stato (20/11/2026)
- Regola di lavoro (20/11): ogni commit corregge quello che Leo segnala E porta avanti la roadmap.
- v0.4 (commit ad17387, versione 0.4.0), da provare con Avvia-LumiFi.cmd:
  - Correzioni chieste da Leo: tolto "Non controllare" (il controllo all'avvio c'è sempre; Automaticamente in arrivo, Chiedimi prima attivo); volume con curva percettiva (cubica); Riproduci e Casuale nella pagina Brani; cuore su ogni riga (pieno sui Preferiti) e pulsante ⋯ col menu; il tasto destro apre il menu al RILASCIO del tasto (su Windows non funzionava; da verificare); ricerca centrata davvero, senza "Ctrl F", risultati a sezioni (5 brani per pertinenza: titolo uguale > inizia con > parola > contiene, titolo prima di artista/album; 5 artisti; album e playlist come quadrati) con "Mostra tutti"; mini player quadrato 25–150% (al 25% = 70×70, solo copertina e play al passaggio), striscia 75–150%, 200% tolto; nuova descrizione in Informazioni ("Un music player piccolo e leggero, con audio lossless in alta qualità."); forma d'onda TOLTA da tutto il programma (resta solo la barra, il codice di analisi resta nel motore).
  - Motore nuovo (crates/engine/src/engine.rs + dsp.rs): uscita sempre aperta, gapless, ricampionatore windowed-sinc nostro (solo se l'uscita non segue la frequenza del brano), ReplayGain spento/brano/album, EQ 10 bande con preamp automatico salvato per ogni uscita. Pagina Equalizzatore come nel canvas (curva, profili pronti, A/B, Azzera); vista Avanzata e import AutoEq "In arrivo".
  - Prossimo: EQ avanzato (parametrico) + AutoEq, striscia con coda agganciata, modalità esclusiva, inglese, installer; poi v1.0 Spotify.

## v0.5 (commit ac774ee, versione 0.5.0) — fatta la lista qui sotto, da provare
- Tutti i punti della lista del 20/11 notte sono nel commit. Shuffle: scelta l'opzione 2 (mescola il contesto e poi continua con 50 brani a caso dalla libreria), Leo non aveva risposto.
- Da provare soprattutto su Windows: schermo intero della libreria (ora ShowWindowAsync + finestre opache), mini player che non si ingrandisce, font Segoe UI Variable, striscia nuova, finestra EQ (barra del titolo di sistema), Ctrl/Maiusc+clic.

## Lista per v0.6 (fatta in c97f67a)
- REGOLA (23/11): tutto ciò che non è funzione specifica si copia IDENTICO da LumiPDF (vedi claude/famiglia-lumi.md). Nella prossima versione LumiFi si allinea: grigi chiaro/scuro di LumiPDF (scuro #161618/#1f1f22/#26262a invece di #0d0d0e), token (hover, pressed, field, segment, track, ombre card/pop), raggi e spaziature, barra del titolo, impostazioni, benvenuto, novità dopo l'aggiornamento (releases.json), Informazioni, dialog di aggiornamento, testi. Tavolozza di famiglia nel documento.
- Striscia APPROVATA (23/11, mockup): shuffle e repeat piccoli ai lati di prev/play/next (riga comandi larga 136, titolo e barra più corti a 226, volume centrato sotto il play); sopra il titolo col mouse: freccia libreria, impostazioni, EQ, coda (coda arancione se aperta); CODA AGGANCIATA come Pila del canvas: sotto la striscia a 6 px (sopra se la striscia è agganciata in basso), titolo "Coda" + n brani · durata, "Svuota", brano attuale evidenziato, maniglia per trascinare; si chiude con lo stesso pulsante. (Errore ammesso: questi elementi del canvas erano stati tolti.)
- Striscia: sopra il titolo (zona vuota) scrivere "LumiFi" piccolo e attenuato; col mouse sopra al suo posto compaiono freccia (libreria) e impostazioni.
- Rotella del mouse sul volume: ora salta di ~30 a ogni scatto. Passare a 2% per scatto (touchpad: sommare i movimenti piccoli), ovunque ci sia il volume (barra della libreria, striscia, quadrato).
- Quadrato a riposo: pannello in basso (titolo, artista, barra) più piccolo e compatto, così si vede più copertina; la barra ha la pallina che segue la parte arancione (come nella striscia).
- Coda: spostare i brani su e giù trascinandoli col mouse.
- Coda ridimensionabile trascinandone il bordo sinistro.
- Quadrato: anche in pausa i comandi scendono quando il mouse esce (togliere "in pausa resta su").
- Quadrato al 50% non si sposta: la copertina prende il clic. Trascinare la copertina = sposta la finestra, clic senza movimento = libreria (vale anche per la copertina della striscia).
- Una playlist automatica per ogni cartella aggiunta alla libreria.
- EQ: muovendo i cursori mentre suona l'audio si rovina (i filtri vengono ricreati da zero a ogni modifica). Mantenere lo stato dei filtri e passare ai nuovi valori gradualmente, senza click.
- Testi (la colonna delle lyrics): più larga verso destra, così le righe vanno a capo meno spesso.
- Pulsante EQ della barra: se la finestra dell'EQ è aperta, la chiude (fa da interruttore).
- DA DECIDERE (ricordarlo a Leo): impostazioni centrate come LumiPDF (v0.5) oppure di nuovo allineate a sinistra come prima. Ci dorme sopra.
- Finestra EQ senza la barra del titolo di sistema: barra disegnata da LumiFi come la libreria (trascina, riduci/chiudi).

## Lista del 20/11 notte (fatta in v0.5)
- Libreria a schermo intero: col pulsante ▢ la finestra si ingrandisce ma il contenuto resta piccolo in alto a sinistra e dietro si vede attraverso. Togliere la trasparenza su Windows e far ridisegnare a tutta finestra; provare anche doppio clic e aggancio al bordo.
- Mini player quadrato aperto grande come la libreria (la libreria era ingrandita): aprirlo sempre alla sua misura, impedirne l'ingrandimento, riaprire la libreria ingrandita se lo era.
- Striscia NUOVA (approvata, mockup 20/11): copertina 72 a sinistra; al centro titolo · artista (scorre se troppo lungo) su riga 1 e barra del brano su riga 2; a destra prev/play(26)/next su riga 1 (alzati di 3 px) e barra del volume centrata sotto il play, senza icona altoparlante; freccia "libreria" e ingranaggio piccoli sopra il titolo, attenuati e visibili solo col mouse sopra; copertina col mouse sopra = scurita con freccia, clic = torna alla libreria. Windows angoli dritti, Mac angoli 12.
- Quadrato: tolto il 25%, resta 50–150%. Al 50% solo copertina; col mouse sopra una pillola in basso con indietro/play/avanti; clic sulla copertina = libreria.
- Shuffle NOSTRO, vero: Fisher–Yates con generatore serio seminato dal sistema, nessuna ripetizione finché la lista non finisce, nuovo giro senza brani appena sentiti; coda che mostra i prossimi 50 + "e altri N"; "Riproduci dopo" resta in cima. (Domanda aperta a Leo: shuffle = tutta la libreria, oppure mescola il contesto e poi continua a caso dalla libreria.)
- Brani/album/playlist: Riproduci = pulsante tondo ▶ a sinistra del titolo, Casuale = icona shuffle subito dopo il conteggio.
- Pulsante Mini player tolto dall'intestazione, va nella barra in basso a destra (un po' più grande). Ordine a destra: Mini player, EQ, testi, coda, volume; tutto il gruppo più lontano dal bordo destro.
- EQ come "programmino": pulsante EQ nella barra (arancione se attivo) che apre una finestra propria; selettore preset (pronti + tuoi), "Salva preset" con nome, rinomina/elimina; preset per uscita. Bass boost a parte (interruttore + quantità) e gain in dB (−12…+6, avviso sopra 0). Preset "premade" seri più avanti.
- Impostazioni identiche a LumiPDF: blocco centrato max 1040 px (menu 220 + contenuto), menu con icone su quadratini colorati e selezione grigia, in alto "← Libreria" + titolo "Impostazioni" centrato (ricerca nascosta), titoli 22 Display, riquadri con ombra leggera; barra di riproduzione resta.
- Font come LumiPDF: Segoe UI Variable Text (testi) e Display (titoli) su Windows, fallback Segoe UI su Windows 10; SF Pro su Mac.
- Selezione multipla: Ctrl/⌘+clic, Shift+clic, Ctrl+A, Esc; menu (tasto destro / ⋯) su tutta la selezione: playlist, nuova playlist, Preferiti, Riproduci dopo, coda. In Brani, album, playlist, ricerca.
- Da ricordare a Leo: provare il gapless quando facciamo Spotify; provare ancora cambio frequenza (FLAC hi-res), cambio uscita, ReplayGain. Già confermati: seek, volume, tasto destro, cuore/⋯, ricerca, EQ.
- Testi: niente Whisper; in futuro solo sincronizzazione a mano (tap) con salvataggio .lrc.
- Spotify (v1.0): UNA sola coda, quella di LumiFi, con brani locali e Spotify mescolati e il NOSTRO shuffle; la coda di Spotify non si tocca. Più avanti LumiFi come dispositivo Spotify Connect: quando comanda il telefono si usa la coda di Spotify.

## Stato precedente (19/11/2026, sera)
- v0.1 fatta: motore audio + CLI + CI.
- v0.2 fatta: primo mini player quadrato, musica locale, coda, viste A/B.
- v0.3 (commit 405a13a, versione 0.3.0): prima prova di Leo con il nuovo impianto.
  - LumiFi si apre sulla LIBRERIA; il mini player è un'opzione (pulsante "Mini player" nell'intestazione o Ctrl+L), mai le due finestre insieme. Scelta "All'apertura mostra" in Generale.
  - Libreria come nel canvas: intestazione (logo → impostazioni, Mini player, ingranaggio), barra laterale Album/Artisti/Brani + riquadro Servizi + conteggi. Liste dei brani stile Spotify, ▶ sulle copertine, doppioni nascosti (titolo+artista normalizzati + durata al secondo), barra laterale a icone sotto i 960 px.
  - All'avvio riprende ultimo brano, coda e punto (in pausa); il titolo della finestra/barra delle applicazioni è il brano in riproduzione.
  - Scelta dell'uscita audio funzionante (Impostazioni › Audio), tema sistema/chiaro/scuro.
  - Libreria di Leo: C:\Users\Hyde\Music + F:\Music\House Music, circa 646 brani (molti singoli, quindi ~344 "album"); molti file doppi.
- v0.3 seconda prova (commit 405a13a): feedback di Leo la sera del 19/11, tutto applicato nel commit 1632990 (commit unico, come chiesto da Leo):
  - Libreria SENZA barra del titolo di sistema: l'intestazione è la barra della finestra come in LumiPDF (trascina = sposta, doppio clic = ingrandisci, riduci/ingrandisci/chiudi disegnati da LumiFi; su Mac i semafori dentro l'intestazione).
  - Impostazioni come PAGINA dentro la libreria (non più finestra separata, che si apriva su un altro monitor): elenco sezioni al posto della barra laterale, "← Libreria" per tornare. Ordine: Generale, Aspetto, Audio, Libreria, Equalizzatore, Servizi, Informazioni. ListenBrainz tolto. Anteprime dei mini player che seguono la scelta A/B.
  - Riclic sul brano in riproduzione = pausa (⏸ al passaggio del mouse). Colonna durata spostata a sinistra.
  - Mini player NON più ridimensionabili col bordo (l'aggancio di Windows li deformava): dimensioni fisse 75/100/125/150/200% dal menu del tasto destro. Il menu (finestra popup) ha anche: posizione libera / agganciata in alto / in basso (centrata, area di lavoro dello schermo), sempre in primo piano, forma striscia/quadrato, impostazioni, torna alla libreria, esci. Ingranaggio sui mini player.
  - Quadrato: a riposo solo titolo, artista e barra (senza tempi); col mouse sopra sale il pannello con tempi, comandi e volume (animato 200 ms, scende dopo 500 ms, in pausa resta su); puntina/impostazioni/espandi solo col mouse sopra.
  - Striscia: nuova forma d'onda (26 barre larghe, alte 22, arrotondate, medie dei picchi). Anteprima mostrata a Leo; se non piace si cambia.
  - Coda a destra (salta, sposta su/giù, togli), menu tasto destro su brani/album (riproduci dopo, aggiungi alla coda, Preferiti, playlist, nuova playlist con questi brani, vai all'album), Preferiti col cuore e playlist .m3u8 in data_dir/playlists (nuova, rinomina, elimina).
  - Ricerca nell'intestazione (Ctrl+F): campo di testo scritto per gpui (text_input.rs, dall'esempio di gpui); brani/album/artisti, senza accenti; Invio suona il primo risultato, Esc chiude. I tasti del player usano il contesto "Player && !TextInput".
  - In riproduzione (copertina grande o icona microfono): testi sincronizzati da .lrc accanto al brano, tag, cache o LRCLIB (ureq + rustls), riga attuale evidenziata e clic su una riga = salta lì; altrimenti PROSSIMI.
  - Aggiornamenti come LumiPDF: controllo release GitHub all'avvio (impostazione), pulsante Aggiorna col pallino, finestra con le novità ("Scarica da GitHub" finché non c'è l'installer), versioni beta.
  - Benvenuto in 5 passi al primo avvio (benvenuto, tema, cartelle, account "In arrivo", aggiornamenti).
- Prossimi passi: prova di Leo; poi v0.6 (EQ, gapless con uscita unica, resampler), striscia + coda agganciata, inglese, installer.
- Qualità audio: il primo test era un MP3 a 128 kbps; Leo prova con un FLAC.
- Limite noto: il motore riapre l'uscita audio a ogni brano e a ogni seek. Da sostituire con un'uscita unica sempre aperta quando si fa il gapless (v0.6). Su Windows, se file e scheda hanno frequenze diverse, oggi converte Windows: in v0.6 resampler nostro di qualità.
- Non ancora verificato su hardware vero: barra della finestra custom e trascinamento/aggancio del mini player su Windows e Mac, menu popup, cambio automatico della frequenza su CoreAudio, aspetto delle finestre su Mac (barra del titolo trasparente).

## Come si compila (decisione 19/11)
- Prove di Leo: compilate in locale sul suo PC Windows (Rust + Git + Visual Studio Build Tools C++; repo in C:\Users\Hyde\Documents\LumiFI; esclusione Defender per .cargo, .rustup e la cartella del repo). Dopo un commit basta il doppio clic su `Avvia-LumiFi.cmd` (git pull + cargo run --release -p lumifi). Quindi i commit di lavoro vanno fatti SENZA [build].
- macOS non si può compilare da Windows (SDK Apple, compilatore Metal, codesign): le build Mac si fanno dalla CI (Actions › CI › Run workflow, scelta piattaforma all/windows/macos).
- Release: da GitHub (tag vX.Y.Z → bozza di release).
- Formato Windows: per ora va bene l'exe portable per le prove. Più avanti il portable si elimina e le release Windows diventano un installer (come LumiPDF), anche per l'auto-aggiornamento e l'associazione dei file audio.
- Leo preferisce più cose in un commit unico, così le prova insieme.

## Decisioni
- Nome: LumiFi (per ora, si può cambiare). Chi ci lavora e testa: Leo (usa Spotify, PC Windows).
- Piattaforme: macOS Apple Silicon (versione attuale) prioritario, Windows x64.
- CI: a ogni push solo fmt, clippy e test su Linux. Build macOS/Windows solo a mano (Actions, con scelta della piattaforma) o con [build] nel messaggio di commit. Release in bozza a ogni tag vX.Y.Z (deve coincidere con la versione in Cargo.toml).
- Stack: Rust. UI: gpui 0.2.2 da crates.io (scelta di Leo). Patch locale di xattr 0.2.3 in patches/. Motore in crates/engine (Symphonia 0.6 + symphonia-opus, cpal 0.18, rtrb). CLI: crates/cli, binario `lumifi-cli`. App: crates/app, binario `lumifi` (libreria con rusqlite bundled, image, dirs, serde_json, ureq per LRCLIB e GitHub).
- REGOLA (19/11): l'interfaccia segue il canvas il più fedelmente possibile; niente versioni "ridotte" di quello che è stato approvato. Quello che non funziona ancora si mostra con "In arrivo", senza fingere.
- Uscita audio: prima di tutto quella del sistema (altoparlanti, cuffie, Bluetooth); il DAC è solo una delle uscite possibili. Predefinita: "Segui il sistema".
- FUTURO (tenere predisposto nel backend, non ancora implementare): scegliere dove esce l'audio come in Spotify Connect. Nel motore prevedere un'astrazione "destinazione di uscita" (dispositivo locale / dispositivo Spotify Connect / in seguito AirPlay e simili).
- Finestre (decisione 19/11 sera): si apre sulla LIBRERIA, senza barra del titolo di sistema (come LumiPDF); il mini player (striscia o quadrato) è un'opzione della libreria con dimensioni fisse dal tasto destro (75–200%) e aggancio al bordo in alto/in basso; sempre in primo piano solo se attivato (20/11: quadrato 25–150%, striscia 75–150%). Le impostazioni sono una pagina della libreria. Al mini player si aggancia solo la coda; l'equalizzatore si apre nella sua finestra (vista avanzata).
- Visualizzazioni (20/11): la forma d'onda è TOLTA ovunque per ora (non veniva bene), si potrà rimettere; resta solo la barra. Prima: SOLO A (barra) e B (forma d'onda), SOLO nel mini player. La vista C (spettro) è ELIMINATA (Leo la odia). Niente pulsante "Vista" sul mini player: la scelta A/B sta nelle impostazioni (resta anche il tasto V). Nell'app completa e in "In riproduzione" mai la forma d'onda: barra di avanzamento classica tipo Spotify.
- Formato e qualità (es. FLAC 24/96): nascosti di default, si mostrano da Impostazioni › Audio.
- Identità visiva: tema scuro nero (#0d0d0e, superfici #131314/#18181a) + accento rosso-arancio #F0613D (stessa saturazione e luminosità del blu #3d6bf0 di LumiPDF, tonalità opposta). Icone sopra l'accento in nero (#111). Testo accento: #ff9b80 su scuro, #c2401f su chiaro. Esiste anche il tema chiaro.
- Icona: quadrato arrotondato #F0613D con tre onde sonore verticali e simmetriche, nere, ridotte all'80%.
- File: LumiFi può essere l'app predefinita per i file audio (FLAC, MP3, WAV, M4A/ALAC, AIFF, OPUS, OGG) e le playlist M3U; icona del file = foglio con le onde e una fascia #F0613D con l'estensione.
- Servizi (MOLTO importante: entrando da Spotify devono esserci le playlist dell'utente, come in Sonora): moduli spenti di default, compaiono solo se attivati. Spotify via librespot (Premium): playlist, brani che ti piacciono, riproduzione nel nostro motore. Apple Music: playlist di Music.app via AppleScript, audio da Music.app. YouTube Music: allo studio. Last.fm opzionale (ListenBrainz tolto il 19/11).
- Spotify Wrapped (far contare gli ascolti su Spotify): RIMANDATO, se ne riparla dopo il modulo Spotify.
- Spotify offline: RIMANDATO alla v2.
- Versione locale al posto di Spotify: SCARTATA, non si fa.
- Idee extra approvate: "Wrapped" personale con statistiche locali; ricerca unica libreria + Spotify ma spenta di default (si attiva nelle impostazioni); testi sincronizzati da subito (LRCLIB + file .lrc); icona nella barra dei menu Mac; su Windows titolo del brano nella barra delle applicazioni (fatto) + comandi nella miniatura; timer per dormire come opzione poco in vista (menu tasto destro / menu Riproduzione).
- Aggiornamenti identici a LumiPDF: controllo delle release GitHub all'avvio; "Automaticamente" o "Chiedimi prima" (predefinita); pulsante "Aggiorna" col pallino + finestra centrale con le novità. Interruttore "Versioni beta" visibile in Impostazioni › Generale.
- Informazioni (About) come LumiPDF: icona, "LumiFi x.y.z", "Fatto da hydese · @hydesee", descrizione, novità, GitHub, note di rilascio, GPL v3 (fatto).
- Benvenuto al primo avvio (5 passi): benvenuto → chiaro/scuro/sistema → cartella della musica → collega account → come aggiornarsi.
- Impostazioni: Generale, Aspetto, Audio, Libreria, Equalizzatore, Servizi, Informazioni (Aspetto seconda per scelta di Leo).
- Audio: hi-res, cambio automatico di frequenza; modalità esclusiva come interruttore spento di default; gapless, crossfade, ReplayGain (spento/brano/album).
- Libreria: cartelle su disco interno, esterno o NAS; SQLite; viste album/artisti/brani/cartelle; modifica tag e copertine; playlist .m3u; coda modificabile; doppioni nascosti.
- EQ: motore parametrico biquad; vista semplice 10 bande + avanzata parametrica; import AutoEq; preamp automatico; EQ per dispositivo di uscita.
- Lingue: italiano e inglese (oggi l'app è solo in italiano).
- Firma: niente account Apple per ora; SignPath Foundation per Windows da richiedere.
- Roadmap: v0.1 fondamenta (fatta) → v0.2 mini player (fatta) → v0.3 libreria, mini player, impostazioni, coda, playlist, ricerca, testi, aggiornamenti, benvenuto (fatta, in test) → v0.6 qualità, gapless con uscita unica, resampler, EQ → v1.0 Spotify per primo, poi gli altri servizi; prima della v1.0 l'exe portable viene sostituito da un installer Windows.

## Jam (dopo la v1.0, piano del 23/11)
- Cos'è: ascoltare insieme da casa propria. Ognuno suona Spotify dal suo account Premium nel suo LumiFi; tra i LumiFi viaggiano solo comandi (coda, "brano X parte alle ore Y"), mai l'audio. Separata dalla Jam di Spotify: coda e server nostri. Solo brani Spotify, niente brani locali (esclusi del tutto per ora).
- Server: Cloudflare Workers + Durable Objects, un oggetto per jam, WebSocket con ogni LumiFi. Il server tiene l'ordine della coda, chi c'è, cosa suona e da quando.
- Ruoli: il capo (chi crea) decide i permessi degli ospiti nelle impostazioni della jam (es. ospiti possono saltare sì/no). Ospiti aggiungono brani; la coda è nell'ordine in cui vengono aggiunti. Chi è nella jam ascolta solo la jam (per ascoltare altro esce).
- Massimo 10 persone. Si entra con codice corto o link lumifi://jam/CODICE. Niente chat né reazioni (troppo lavoro/banda).
- Sincronizzazione (ognuno a casa sua, basta stare entro 50–100 ms): orologio comune stile NTP via WebSocket; ogni comando è "parti al secondo S alle ore T" (T ≈ +500 ms); correzione della deriva: sotto ~40 ms niente, in mezzo velocità ±0,5% col nostro ricampionatore, oltre ~0,5 s salto.
- Problemi noti: tutti Premium; brani non disponibili in un paese → saltati per quella persona con avviso; precarico del brano dopo; EQ e volume personali; client non ufficiale.
- Ordine di lavoro: Spotify v1.0 → server jam → sincronizzazione → pannello Jam accanto alla coda → prova vera con un amico misurando lo scarto.
- Jam, risposte di Leo (23/11): se il capo se ne va il ruolo passa al primo ospite entrato; nome nella jam = nome del profilo del servizio (Spotify/YouTube Music); a fine jam "Salva la jam come playlist".
- Jam con servizi diversi (DEVE esserci): chi usa YouTube Music entra nella jam. Il server tiene il brano "astratto" (titolo, artisti, durata, ISRC se c'è); ogni LumiFi lo cerca nel proprio servizio (ISRC, poi titolo+artista+durata ±3 s, su YouTube la versione solo audio, non il videoclip); se non lo trova lo salta per sé con avviso; correzione manuale possibile. Durate diverse tra versioni: sincronizzazione per posizione, a fine brano si aspetta chi ce l'ha più lungo.
- YouTube Music come servizio: nessuna API ufficiale, interfacce interne (tipo ytmusicapi / ytmapi-rs), login via cookie e "PO token" (da marzo 2025): fattibile ma fragile, va sistemato quando Google cambia.
- SoundCloud come servizio (richiesto 23/11): API ufficiale riaperta nel 2026, registrazione self-service solo con Artist Pro (serve a Leo per creare l'app); streaming AAC HLS. Nella jam i brani SoundCloud gratuiti si possono suonare per tutti.
- Più casse insieme (idea "LumiBT", 23/11): meglio come opzione di LumiFi (Impostazioni › Audio, "Suona su più uscite insieme") che come programma a parte. Un flusso per cassa; molte chiavette reggono bene 2–3 casse, con 5 meglio 2 chiavette. Serve taratura del ritardo per cassa (cursore o test automatico col microfono) e correzione della deriva col nostro ricampionatore. Alternative già esistenti: Dispositivo multi-uscita su Mac, modalità party della marca (JBL PartyBoost/Auracast, Sony Party Connect). Chiesto a Leo marca/modello delle casse.
- Casse multiple: deciso (23/11) che sarà un PROGRAMMA SEPARATO, nome provvisorio LumiBT, da fare dopo aver finito LumiFi. README dell'idea scritto il 23/11 (cattura audio di sistema, uscite multiple di qualsiasi tipo, ritardo per uscita, taratura col microfono, correzione deriva, icona nella barra, gruppi).
- Mac (23/11): Leo comprerà presto un Mac → da lì le build di prova Mac le fa lui in locale (serve uno script tipo Avvia-LumiFi.command: git pull + cargo run --release; prerequisiti Xcode Command Line Tools + Rust). Le release restano sulla CI di GitHub.
- Launcher di famiglia (idea 23/11, ispirato ad ArtCraft Launcher / Creative Cloud): programma piccolo in Rust che scarica, installa, apre e mostra lo stato degli altri programmi da un catalogo su GitHub; ha senso dal terzo programma in poi. Ogni app tiene comunque il suo aggiornamento.
- Nome della famiglia (23/11): "Lumi" viene da LuminaPDF e forse cambierà se Leo trova un nome migliore. Meglio decidere prima della 1.0 di LumiFi e prima del launcher.
- Idea Mac (24/11): terzo mini player "Isola", solo Mac: un player piccolo attaccato alla tacca (notch) dei MacBook, come una Dynamic Island finta (stile NotchNook / Alcove / boring.notch). Chiuso: nero come la tacca, copertina piccola a sinistra e barrette animate a destra; col mouse sopra si allarga con titolo, barra e comandi. Tecnica: finestra senza bordi sopra la barra dei menu, posizione e misura della tacca da NSScreen (safeAreaInsets / auxiliaryTopLeftArea, macOS 12+); senza tacca (Mac mini, iMac, schermo esterno) pillola in alto al centro o spenta; si nasconde con le app a schermo intero. Da fare quando Leo ha il Mac.
  - Riferimento scelto da Leo (24/11, foto): aperta, nera con angoli in basso arrotondati; in alto copertina quadrata arrotondata a sinistra, titolo (+ badge E se esplicito) e artista accanto, barrette animate piccole in alto a destra; sotto barra del brano con tempo trascorso a sinistra e rimanente a destra; sotto ancora indietro / pausa / avanti al centro e icona dell'uscita audio a destra. Colori LumiFi: barra e play nell'accento.
- Skin del mini player (idea 27/11, decisa la direzione): formato NOSTRO `.lumiskin` = zip con `skin.json` (misura, angoli, sfondo, elementi con posizione: copertina, titolo, artista, tempo, barra, volume, pulsanti con stati, testo, immagini, spettro) + PNG/SVG + font opzionale + preview.png. Solo descrizione, niente script; limiti di misura. Striscia e quadrato riscritti come skin incluse; modalità creatore con ricarica dal vivo ed errori chiari; doppio clic sul file = installa. NIENTE compatibilità con le .wsz di Winamp (deciso da Leo). Forme libere dopo (prima rettangoli con angoli). Solo per il mini player, non per la libreria. Proposto di farlo dopo Spotify.
- Temi della libreria (idea 27/11, stile Discord): non skin ma combinazioni di colori sui token che esistono già in theme.rs (sfondo, barre, superfici, testo, accento). Proposta: temi pronti (Scuro, Chiaro, Mezzanotte/nero puro, più alcuni colorati), scelta dell'accento dai 11 colori di famiglia, e file `.lumitheme` (JSON di colori) per chi vuole crearne.

## Beta 0.12 — note (2 dic 2026)
- Colore copertina: SEMPRE VIVACE. Scegliere i colori più accesi (stile Palette: saturazione × presenza), non la media. Saturazione spinta, luminosità bassa (testo leggibile). Disposizione: quella che rende meglio (probabile 2 colori affiancati che sfumano in basso). Copertine in bianco e nero: accento del tema, tenue. FERMO, niente movimento (lagga).
- Skin (dalla prova di turtle_cassette):
  - Le immagini animate (WebP/GIF) non si animano: gpui anima solo un `img` con id; dare un id agli elementi image delle skin.
  - Forma "mask" su Windows: la finestra viene tagliata (lato destro). Controllare la scala della regione (DPI / punti vs pixel) e cosa succede quando la skin cambia misura nell'editor.
  - Editor delle skin un po' buggato: da rivedere (chiedere a Leo i dettagli).
  - Possibile: immagine di riserva per la copertina quando manca.
- Precaricamento: oggi si prepara solo il brano successivo (chiave + apertura stream, l'audio arriva poi in streaming). Per la prossima: preparare 2-3 brani della coda, scaricare in anticipo l'inizio di ognuno, e prepararlo anche quando l'utente clicca "Riproduci dopo" o salta. Valutare una piccola cache su disco dei brani ascoltati di recente.
- Skin: LumiFi fa installare una skin sola (segnalato da Leo). Ipotesi: install() decide la cartella dal "name" in skin.json, quindi due skin con lo stesso nome (es. turtle_cassette originale e quella modificata) si sostituiscono; verificare anche la lista in Impostazioni › Aspetto. Idea: se il nome c'è già chiedere "Aggiorna o tieni entrambe".
- Mini player a striscia: scelta la C2 (tavola "C · casuale, ripeti, EQ"). Pillola con il colore della copertina dietro (scuro e vivace), copertina tonda, titolo + "artista · tempo", casuale · precedente · play (bianco) · successivo · ripeti, poi menu ⋯ con Equalizzatore e Coda. Torna alla libreria cliccando sulla copertina (niente voce nel menu). Casuale/ripeti accesi = bianchi con puntino. Progresso: linea sottile sul bordo in basso. Su Windows la finestra prende la forma della pillola.
- Mini player quadrato: esce dal programma e diventa una skin inclusa ("Quadrato"), installata con LumiFi e attivabile da Impostazioni › Aspetto › Skin. Il mini player di LumiFi resta solo la striscia (togliere la scelta Striscia/Quadrato da Impostazioni e dal menu del tasto destro). Chi usa il quadrato passa da solo alla skin. Verificare che il formato skin copra tutto quello che fa il quadrato (eventualmente il colore della copertina dietro).
- Skin editor: "innumerevoli bug" da risolvere (Leo). Fare un giro completo: creare, spostare/ridimensionare, annulla/ripeti, salvare, esportare .lumiskin, anteprima sul mini player, cambio misura della skin vs forma.
- Spotify Connect "a volte bugga" (Leo): chiedere quando. Noti: coda e brano evidenziato non seguivano il dispositivo remoto (sistemato in 0.11), titolo che apriva l'album sbagliato (sistemato).

## Beta 0.13 — note (3 dic 2026, dallo screen della 0.12)
- DIMENTICATO: la coda agganciata alla striscia è rimasta vecchia. Rifarla come la striscia nuova e la coda della libreria: angoli tondi, staccata, stessi colori (copertina dietro), righe 56 px tonde, tab Coda/Cronologia, niente ▴ in un angolo.
- Coda: "17 songs · 0 min" → la durata totale è 0 (non somma i brani Spotify?).
- Striscia: la copertina esce quadrata (l'immagine non viene ritagliata tonda: serve .rounded_full() sull'img). A sinistra si vede una mezzaluna scura: il fondo della finestra sotto la pillola; mettere il colore sul contenitore principale.
- VERIFICA VISIVA (da usare sempre prima di pushare UI): /home/claude/tools/shot.sh <secondi> <out.png> avvia LumiFi in Xvfb :99 con Vulkan software (lavapipe) e profilo di prova in /tmp/lfhome (tema scuro, mini player, 3 brani in /tmp/lfmusic con copertine finte, audio "null" via .asoundrc). Senza window manager bisogna rimappare le finestre (lo script lo fa). Su Linux la forma della finestra (pillola) non si vede: è solo Windows.
- Dallo screen di prova della 0.12: copertina quadrata confermata; il titolo lungo scorre ma viene tagliato di netto a sinistra (sfumare i bordi del testo).

## Beta 0.14 — note (8 dic 2026)
- Jam: server pubblicato su Cloudflare (`server/jam`, Worker `lumifi-jam`), indirizzo in `crates/app/src/jam/mod.rs` (`DEFAULT_SERVER`; `LUMIFI_JAM_SERVER` per provarne un altro). Leo ha deciso di tenere l'indirizzo workers.dev. NON cambiare il sottodominio dell'account: lo usa anche `lumipdf-gate`.
- Pubblicare di nuovo il server: `npx.cmd wrangler deploy` in `server/jam` (in PowerShell `npx` da solo è bloccato).
- Jam, provata da soli sul PC di Leo (8/12): creare, aggiungere, pausa, avanti, fine brano, uscire. Manca: ritocco di velocità ±0,5%, link `lumifi://` nell'installer, prova vera con un amico.
- Nella Jam la coda personale viene messa da parte e torna all'uscita; casuale, ripeti e riordino sono bloccati; Play a Jam vuota fa partire per tutti il brano mostrato.
- Deciso da Leo (8/12): nella 0.14 anche la versione Mac, se possibile; i bug dell'editor delle skin li cerca Claude sul PC di Leo.
- Spotify Connect (Leo, 8/12): collegandosi a un dispositivo a volte dà errore e riprovando va; uscendo da Connect LumiFi crasha.
- Connect, causa trovata nel log del 2/12: LumiFi gestiva i comandi uno alla volta e restava occupato ad aspettare la rete; il ritorno su LumiFi dava "410 Gone", poi una notizia vecchia lo rimetteva in pausa. Ora comandi, invii e richieste in arrivo sono separati, si riprova da soli, le notizie vecchie sono ignorate per 5 s e i brani remoti si aprono in sottofondo. Il crash all'uscita da Connect NON è mai comparso nel log (probabile blocco della finestra): da confermare con un secondo dispositivo.
- Editor delle skin: corretti il crash eliminando l'elemento in cima, selezione, annulla/ripeti, valori scritti, trascinamento, immagini, esportazione, "Usa questa skin" che creava copie, traduzioni.
- Jam: ritocco di velocità ±0,5% tra 40 ms e 0,5 s di scarto (`Varispeed` in `dsp.rs`); link `lumifi://jam/CODICE` registrati dall'installer e dal Mac. Gira un solo LumiFi alla volta: il secondo passa file e link al primo (`handoff.rs`).
- Coda (Leo, 8/12): col mouse su un brano la riga si attenua e sulla copertina compare play (pausa sul brano che suona).
- Mac: la release pubblica anche `LumiFi-macos-arm64.dmg` (solo Apple Silicon, firma ad hoc). Su Mac l'aggiornamento apre la pagina della release. Provata l'8/12 su un MacBook M1 Max con macOS 27.2.1: all'inizio il processo restava fermo prima di partire (`_dyld_start`, 96 KB, nessun log) perché la conferma di "Apri comunque" non andava a buon fine con la password; con il Touch ID si è aperta. Passaggi nel README. Da correggere: sugli schermi non Retina l'interfaccia esce a metà grandezza (visto nella foto di GitHub).
- Primo avvio su Windows (visto su GitHub): la scansione può fallire con "database is locked" su un'installazione nuova. Da correggere.
- La release avvia LumiFi una volta su Windows e su Mac prima di pubblicare e conserva una foto dello schermo nella run.
- Uscita senza anteprima sul PC di Leo (scelta sua). Da provare: Connect con un altro dispositivo, editor delle skin, Jam con un amico, Mac.

## Beta 0.15.1 — note (9 dic 2026)
- Account bloccati: Spotify rifiuta la chiave audio a sempre più account (anche vecchi, anche Premium). Deciso da Leo: **Soloist**, il lettore ufficiale di Spotify senza finestre, su Windows e Mac. Chi NON è bloccato continua col motore di LumiFi: Soloist non si accende mai per loro.
- Come funziona (`spotify/soloist.rs`): LumiFi lo scarica dal sito di Spotify quando l'utente lo chiede (i termini vietano di includerlo), lo avvia nascosto, lo chiude all'uscita, lo riscarica dopo 60 giorni o se è scaduto (le build durano 90 giorni, codice di uscita 10). La musica gli arriva via Spotify Connect; il suo WebSocket locale serve solo a sapere se è collegato. La chiave è dell'utente, sta in `soloist/setup.json` nei dati di LumiFi e non finisce mai nel registro.
- Guida (`library_window/soloist_guide.rs`): perché, chiave, scelta del dispositivo nell'app Spotify, fatto; va avanti da sola. Si apre da sola una volta quando l'account risulta bloccato (controllo dopo il primo accesso), poi da Impostazioni › Servizi, dal benvenuto e dal pulsante "Risolvi" nell'avviso.
- Limiti con Soloist: niente equalizzatore, dissolvenza e Jam per i brani Spotify.
- Esclusi: chiavi API personali (il blocco è sull'account), Web Playback SDK (5 utenti), eSDK (solo aziende), aggirare la protezione (PlayPlay, CDM).
- Mac: barra a tutto schermo col colore della finestra (come LumiPDF), coda agganciata come finestra figlia della striscia, niente ombra di sistema su striscia, coda e menu, scala riletta sugli schermi non Retina. Codice in `platform_mac.rs`.
- Da provare: Soloist dall'inizio alla fine con un account bloccato (Mac del padre), tutte le correzioni Mac su un Mac vero.
- Numero deciso da Leo: 0.15.1 (la 0.15.0 non è mai uscita). Uscita senza anteprima sul PC di Leo (scelta sua).
- 0.15.2 (stesso giorno, "fai direttamente la 15.2 con tutto sistemato"): barra del player centrata davvero (il margine a destra contava nella divisione dello spazio; ora la parte centrale prende ciò che lasciano i pulsanti a destra). Prima di pubblicare, guardati a schermo su Windows con un profilo separato (`LUMIFI_PROFILE`): benvenuto (6 pagine), riga Soloist e tutti i passi della guida (stati finti, nessun download, nessuna chiave), player a 5 larghezze con un brano di 1:03:57, striscia, coda che segue la striscia, menu del tasto destro. Resta da provare: Soloist vero con un account bloccato, tutto il Mac.

## Beta 0.15.3 — uscita (9 dic 2026)
- Leo dopo la prova con Soloist: "soloist funziona ma il nostro programma lagga, la striscia diventa incomandabile, volume e il resto funzionano male".
- Cause trovate: (1) la striscia, le skin e la coda mostravano il brano fermo di LumiFi e non quello di Soloist; (2) ogni comando (pausa, volume, posizione, casuale) si vedeva solo quando tornava dai server di Spotify, un secondo o due dopo, e un secondo clic nel frattempo annullava il primo; (3) la rotella e i tasti del volume partivano dal volume interno di LumiFi, quindi con Soloist restavano fermi su un passo; (4) ogni brano scelto chiedeva di nuovo la chiave a Spotify, aspettava il rifiuto e solo dopo passava a Soloist; (5) Soloist in pausa dopo un riavvio non prendeva più i pulsanti.
- Correzioni: `Playback::follow_elsewhere` (ogni 300 ms) tiene il dispositivo comandato (`Elsewhere`) e le finestre leggono `shown_*` (brano, copertina, pausa, posizione, volume, casuale, "· su <dispositivo>"); la coda di LumiFi va sullo stesso brano di Soloist e ne ricorda il punto. In `connect.rs` ciò che si chiede si vede subito (`Asked`, 4 s), le notizie vecchie di Spotify non lo annullano. Con Soloist pronto LumiFi non riprova più ad aprire i brani da sé. Muto con Soloist = volume a zero e ritorno.
- Visto solo nei test automatici: il caso con Soloist va provato con l'account bloccato. Il rallentamento sul Mac: chiesto a Leo il registro del Mac per vedere se c'è altro.
- Tasti multimediali del Mac (chiesto da Leo: "i tasti del mac mandano avanti e indietro le canzoni"): F7 indietro, F8 play/pausa, F9 avanti, anche cuffie/AirPods e il riquadro "In riproduzione" del Centro di Controllo (con la barra per spostarsi nel brano). `media_keys.rs`: MPRemoteCommandCenter + MPNowPlayingInfoCenter (titolo, artista, album, durata, posizione), un oggetto Objective-C nostro riceve i comandi. Funziona anche con Soloist (segue `shown_*`). Il Mac manda i tasti all'ultima app che ha suonato: se suona anche l'app Spotify, vince chi ha suonato per ultimo. Compilato per il Mac solo come controllo a parte: va provato sul Mac.

## Beta 0.15.4 — uscita (10 dic 2026)
- Leo: "con canzoni con copertine bianche il player non diventa mai bianco" (es. "Burn It Down"). Deciso: con una copertina chiara e senza colori (`glow::light_without_colour`: nessun colore vivo e luminosità media ≥ 0,4, circa #aaa) e il colore della copertina acceso, sul tema scuro la barra del player della libreria, la striscia (e il quadrato) e la coda agganciata usano il tema chiaro con l'accento dell'utente (`Theme::for_player`). La sfumatura in alto diventa argento (luminanza 0,22, il testo bianco resta leggibile anche su "forte"); sul tema chiaro quella sfumatura è appena accennata. Le copertine colorate restano come prima. Le skin non cambiano. Visto a schermo sul PC di Leo con "Burn It Down" (barra, striscia, coda, sfumatura argento) e "Aerials" (colorata, invariata).
- Leo (dopo averlo visto): "perché cambiare la barra sotto se nessun'altra canzone di colore la cambia" → scelta 2: la barra del player della libreria prende i colori della copertina per tutti i brani, come la striscia (primo colore da sinistra, secondo da destra, alpha 0,5, spariti al 45 % da ogni lato, dissolvenza tra i brani con `StripGlow`). Disattivabile: `bar_colour` in Impostazioni › Aspetto «Colore della copertina sul player» (acceso di default; spento = barra grigia come prima, anche con le copertine bianche). Copertine bianche ("quella bianca non ha una sfumatura"): base grigio chiaro `LIGHT_BASE` con il bianco che entra dai lati (alpha 0,95), sulla barra e sulla striscia. Visti a schermo: "Burning Heart" (rossa), "Flower In A Hurricane" (magenta e viola), "Burn It Down" (bianca: barra, striscia, coda), interruttore acceso/spento.
- Aggiornamento automatico su Mac (Leo: "dovevi farlo uguale a LumiPDF", la 0.15.4 è stata annullata a metà per metterlo dentro): `updates.rs` usa `LumiFi-macos-arm64.dmg` + `.sha256` della release. Come LumiPDF, solo per un LumiFi.app in una cartella scrivibile (non dal disco montato `/Volumes`, non da una copia "AppTranslocation"). Dopo il download: `hdiutil attach` in sola lettura, `ditto` dell'app in `updates/new/LumiFi.app`, `hdiutil detach`. All'uscita (automatico) o con "Riavvia per aggiornare": uno script `sh` aspetta che LumiFi si chiuda, sposta la vecchia app da parte, mette la nuova al suo posto (se fallisce rimette la vecchia), toglie la quarantena e, per il riavvio, la apre. Benvenuto: su Mac ora c'è la scelta Automaticamente / Chiedimi prima. Non provato su un Mac vero: si vedrà dalla 0.15.4 alla versione dopo.


## Beta 0.16 — pulizia (13 dic 2026, in prova sul PC di Leo prima della release)

- Ricerca (bug di Leo): Invio faceva partire il primo brano → ora apre tutti i risultati; mentre
  scrivi compaiono i risultati veloci sotto il campo (4 brani Spotify, 2 artisti, 2 album,
  2 playlist, 3 brani del computer, "Tutti i risultati"); indietro da artista/album/playlist
  torna ai risultati (la pagina Cerca ora entra nella cronologia).
- Pausa andando avanti nei brani Spotify: il clic sulla barra manda due salti; il secondo
  arrivava mentre il brano si riapriva e lo riapriva in pausa. Corretto in `seek_to`.
- Un solo LumiFi: la seconda copia senza file da aprire usciva solo se ne aveva; ora lascia
  `lumifi://show` e quella aperta torna davanti.
- Copertine bianche rifatte come chiesto da Leo: niente player tutto bianco; il bianco è un
  colore dell'algoritmo con peso 0,012 (i colori vivi pesano fino a 1): copertina bianca →
  bianco dai lati (argento nella libreria), copertina bianca con un segno colorato → colore da un
  lato e bianco dall'altro. Alone del colore d'accento attorno al tasto play (barra e striscia).
- Zoom della libreria: Ctrl + / Ctrl − / Ctrl 0 e riga in Impostazioni › Aspetto (67–175 %).
- Rotella premuta: clic centrale e poi su/giù, come nel browser.
- Aggiunte durante la prova sul PC di Leo (13 dic):
  - Zoom anche con Ctrl + rotella, riquadro "Zoom N %" a schermo, "100 % (predefinito)" in
    Aspetto. Tolta la voce "Cerca" dalla barra laterale (c'è il campo in alto).
  - Bianco della copertina sulla barra: tre sfumature sovrapposte dal bordo (portata 0,44,
    "hold" 0,6: pieno per un tratto e poi sfuma), testo e icone scuri sopra (`glow::ink_over`).
    Alone dell'accento più largo e tenue. Leo: "stessa curva" → sulla barra tutti i colori
    usano la curva del bianco (forti come il bianco, `bar_alpha`); testo scuro dove il colore
    sotto è chiaro (`glow::ink_on`, luminanza ≥ 0,3).
  - Scorrimento morbido della rotella (`autoscroll::Smooth`, a tempo, 35 ms).
  - Artisti e album cliccabili ovunque (righe, Home, ricerca, barra); album senza dettagli dei
    brani ricaricati; id degli artisti degli album salvati (`SpAlbum::artist_ids`).
  - Profili: `Page::SpUser` (playlist pubbliche, poi Informazioni: follower, seguiti, playlist,
    artisti recenti), `Page::SpPeople` (liste follower/seguiti). Segui/smetti:
    `/socialgraph/v2/following` POST/DELETE (endpoint interno non documentato: da confermare
    con Leo che funzioni).
  - File di copertine che scorrono di lato (`parts::carousel`): frecce bianche al passaggio del
    mouse, Shift + rotella.
  - Sfumature senza righe né quadratini: lo sfondo, la barra e la striscia sono calcolati da
    LumiFi alla misura esatta dello schermo, già mescolati col colore sotto (opachi) e con un
    arrotondamento casuale di mezzo gradino (dithering); la scheda video li copia e basta.
    Prima: gradienti a strati (ognuno arrotondato) e uno sfondo 360×240 con grana, allargato
    (la grana diventava quadratini). `glow::sharpen`, `glow::fade_picture`, `FadeCache`.
  - Menu del tasto destro: "Aggiungi a playlist ›" apre di lato la lista (ricerca, "Nuova
    playlist", ordine per uso: `settings.playlist_use`, poi fissate, poi ordine della libreria).
    "Avvia la radio del brano": `/inspiredby-mix/v2/seed_to_playlist` di Spotify →
    playlist radio caricata e suonata. Lag del menu: le file di copertine disegnano solo le
    schede visibili (`parts::carousel`).
  - Home (Leo): Ascoltati di recente, "Ci torni spesso" (era "Continua ad ascoltare", troppo
    simile), Le tue playlist (nostra riga: ultime ascoltate + scheda "+" verso tutte), Dal
    computer (solo con cartelle aggiunte), poi il resto di Spotify. Pagina playlist ordinabile:
    ascoltate di recente / nome / data di creazione (`SpPlaylist::added`, dalla rootlist).
  - Striscia: stessa curva e sfumatura senza quadretti della barra (`glow::edge_layers`).
  - Ambiente di prova solo sul PC di Leo (mai in git): `.cargo/config.toml` (debug più leggero),
    `.dev/anteprima.ps1`, `.dev/controlli.ps1`, `.dev/tune.json` (valori regolabili dal vivo
    nella versione ridotta: `crate::tune::value`).

## Da fare (segnato da Leo, 10 dic 2026 — "ne parliamo dopo", non iniziare)
- Zoom nel programma (scala dell'interfaccia).
- Clic con la rotella del mouse per scorrere (autoscroll).
- Vari bug nella ricerca: Leo li deve ancora elencare → ricordarglielo e farseli dire.
- (13 dic) Si mette in pausa da solo quando si va avanti nel brano (clic sulla barra del tempo per saltare → pausa). Leo: succede con i brani Spotify, sia dalla barra in basso sia dalla striscia.
- (13 dic) Si possono aprire infinite copie di LumiFi: deve essercene una sola (aprirlo di nuovo porta avanti quella già aperta).
- (13 dic) Idea di Leo: nel centro della barra (e della striscia), dove oggi il colore della copertina sfuma nello sfondo, un po' del colore d'accento (quello del tasto play), tipo un alone tenue intorno al play, che resta fisso. Da decidere; costo trascurabile (un'ombra colorata sul tasto).
- (13 dic) Copertine bianche: Leo non vuole il caso speciale (barra tutta bianca piatta). Proposto: il bianco conta come colore nell'algoritmo e sfuma dai lati come gli altri (più argento chiaro che bianco puro, per leggere il testo bianco). In attesa di "fallo".
- (13 dic) Scartati da Leo: timer per dormire, testi sincronizzati a tap. Roadmap da rifare (la vecchia del 28/11 è superata: siamo alla 0.16); proposta nuova presentata in chat, in attesa di conferma.
- (13 dic) Leo: il Mac è già provato e va bene, Soloist "funziona da dio". Niente firma per ora: su Mac si continua col dmg da attivare con "Apri comunque" e si aggiunge un tap di Homebrew (`brew install --cask`).

## Beta 0.17 "sistemare" (decisa da Leo il 25/12, uscita il 30/12)
Roadmap nuova: 0.17 correzioni → 0.18 editor delle skin (anteprima dentro l'editor, griglia, bordi da trascinare, sfondo a gradiente), tag e copertine modificabili, brani consigliati sotto le playlist ("Simili / Scoperta") → candidata → 1.0. Altri servizi, Jam tra servizi diversi e Isola sul Mac: proposti per dopo la 1.0, Leo non ha ancora detto di sì.
- [compilato il 26/12, da provare con Giulio] Soloist comandato dal suo WebSocket locale (`soloist::Live`, `soloist::command`): pulsanti e volume senza passare dai server di Spotify. Le liste di brani partono ancora da Connect.
- [compilato, da provare con Giulio] Jam anche con Soloist: `Jam::follow_on_soloist` + `sync::plan_far` (brano, pausa, salti; impara il ritardo dei salti). Chi crea la Jam lascia a tutti pausa e avanzamento (si può togliere).
- [fatto] RefCell: l'uscita audio si apre su un altro filo (`engine::open_output`, `Engine::open_with`). Le raffiche vicino a finestre che si chiudono: causa non provata; `windows.rs` scrive nel log i passaggi libreria/striscia oltre 150 ms e il log conta le righe ripetute. Il cursore finisce una volta sola e un caricamento identico già in corso si ignora. Home, pagina playlist e persone disegnano solo ciò che è vicino allo schermo (`parts::only_near`). `learn_owners` salta i nomi visibili (`catalog::is_a_name`).
- [fatto] L'intensità della copertina comanda anche barra e striscia (`glow::edge_level`, `edge_drawn`); "Spento" spegne anche la barra, che si può riaccendere da sola.
- [fatto] Tasti a destra chiari e più grandi a schermo intero, più piccoli a finestra (chiesto da Leo il 26/12); tasto Jam nella barra, con un punto quando si è in una Jam.
- [scritto, da provare con l'account] Profili nella ricerca (`home::search_people`: il nome del tipo non è documentato, prova alcuni nomi e scrive nel log quello buono); copertine a 640 px dove si vedono grandi (`covers::sized`). Campi di testo: parole con Ctrl, Maiusc+Home/Fine, Ctrl+Z/Y, doppio e triplo clic.
- [fatto] Audio: frequenza e gapless sono interruttori veri; modalità esclusiva nascosta finché non c'è.
- Skin di Giulio con nero a destra: serve il suo file `.lumiskin`.
- (30/12, chiesto da Leo) [fatto, visto a schermo] Jam e coda separate: la Jam è un pannellino suo sopra la barra (`jam_panel.rs`, `jam_open`), alto quanto serve; coda e cronologia sono una lista sola (`queue_list.rs`, usata dalla libreria e dalla striscia): brano in ascolto in alto, prossimi, poi "Ascoltati prima"; l'orologio salta alla cronologia. Tolte le schede e le frecce su/giù (si trascina).
- [fatto] Icone del player ridisegnate (piene), pulsanti a destra in una capsula, anche nella striscia.
- [fatto] Sei lingue come LumiPDF: en, it, pt-BR, fr, de, es (`i18n.rs`, `data/*.json`; `tr!` vuole sei testi: it, en, pt, fr, de, es). Un test controlla che ogni lingua abbia tutti i testi. I titoli della Home di Spotify si chiedono due volte: in italiano per riconoscere le righe (`HomeShelf::key`) e nella lingua dell'interfaccia. Da provare con l'account.
- [fatto] Tema "Personalizzato" (base chiara/scura, sfondo, riquadri, testo: `themes::Custom`, scritto intero in `library_theme`), accento di qualsiasi colore, "Colore delle sfumature" (dalla canzone o fisso, `glow_colour`), "Modalità prestazioni" (`performance`: niente sfumature, ombre, testo che scorre e scorrimento morbido). Cursori dei colori: `settings_page/colour_picker.rs`.
- [fatto] Scorrimento: guidato dai fotogrammi (`on_next_frame`) e copertine senza cercare il file a ogni fotogramma. Misurato con `LUMIFI_FRAMES=1` (`frames.rs`) a 2560×1440 su schermo a 144 Hz: Home da 48 a 72 immagini al secondo, pagina playlist da 48 a 144.
- Senza scheda grafica: gpui usa DirectX 11 e prova anche il disegno via software di Windows ("Microsoft Basic Render Driver"): dal codice dovrebbe partire, più lento. Non provato.
- [fatto] Titoli lunghi con "…" (`widgets::OneLine`: quello di gpui li tagliava di netto); un clic velocissimo su un cursore non lo lascia più "in mano".
- (30/12, chiesto da Leo) [fatto, visto a schermo] Lingua: menu a tendina in Impostazioni › Generale, sotto Aggiornamenti (si apre verso l'alto se in basso non c'è spazio). Angoli vivi corretti nelle anteprime dei temi e nel riquadro "Brani che ti piacciono" della Home.
- (30/12, chiesto da Leo) [fatto, visto a schermo su Windows] Curve di Apple ovunque: gli angoli tondi sono superellissi invece di quarti di cerchio (stesso punto sulla diagonale, partono 1,528 volte più lontano, tornano cerchio in pillole e tasti tondi). Si fa negli shader di gpui, copia nostra in `patches/gpui-0.2.2` (vedi `patches/README.md`; per tornare ai cerchi `SMOOTH_REACH` = 1). Vale anche per bordi, ombre, immagini e skin; i bordi tratteggiati restano a cerchio. Velocità uguale a prima. Linux: shader convalidato con naga, non visto. Mac: `shaders.metal` scritto ma mai compilato, lo farà la prima build Mac della CI; poi va guardato su un Mac vero.
- (30/12, chiesto da Leo) Striscia: non è più una pillola piena (lì la curva di Apple non si può vedere), ma una barra con angoli da 24 come la barra del player e la coda agganciata (`STRIP_RADIUS`); copertina a 12 dai bordi, `repeat` simmetrico (21). Copertine non quadrate (es. foto delle playlist): restavano con gli angoli vivi, ora l'immagine viene ritagliata al riquadro e poi arrotondata (`paint_image_cropped` nella nostra copia di gpui).
