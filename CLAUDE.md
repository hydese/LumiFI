# LumiFi — contesto per Claude

Questo file è il passaggio di consegne completo: chi, cosa, come si lavora, com'è fatto il
codice, a che punto siamo e cosa viene dopo. Le decisioni dettagliate (storia di ogni versione,
roadmap, Jam, ecc.) sono in **`docs/SPECIFICHE.md`** (copia del documento del progetto claude.ai
"LumiFi" → `claude/specifiche-v1.md`). Leggerlo prima di lavorare. Le note in fondo sono le più
recenti; quelle più in alto sono la storia. Quando si decide qualcosa di nuovo con Leo, aggiungerlo
lì.

## Chi

- **Leo** (Leonardo Valori) scrive e prova. Usa l'account del padre Giuliano su claude.ai, ma
  LumiFi è di Leo. Studente di Ingegneria Elettronica, PC Windows (repo in
  `C:\Users\Hyde\Documents\LumiFI`), un Mac in arrivo. Usa Spotify Premium.
- **Lingua: italiano**, sempre, in chat, commenti dell'interfaccia, note di rilascio. Il codice e
  i commenti nel codice sono in inglese. L'interfaccia è in italiano e in inglese
  (`crates/app/src/i18n.rs`).
- Stile delle risposte a Leo: corte, dirette, niente gergo inutile. Le parole tecniche solo se
  servono.

## Regole di lavoro (decise da Leo, da rispettare)

1. **"Non fare niente" / "segna" / "aspetta" / "parlami"** = solo parlare o prendere nota, NON
   toccare codice. Si parte solo quando Leo dice di partire ("falla", "inizia", "parti").
2. **Build/release solo quando Leo dice "builda"** (o "buildalo", "fai builda da git").
3. Versioni: **"Beta 0.X"**, in Cargo `0.X.0-beta` (oggi **0.17.0-beta**, uscita il 30 dicembre). La release vera è
   solo la 1.0. Il numero si alza quando si fa la release.
4. Le release pubblicano **solo l'installer** NSIS (`LumiFi-Setup-windows-x64.exe` + `.sha256`),
   mai un exe portable.
5. Tutto ciò che non è una funzione specifica si copia **identico da LumiPDF** (l'altra app della
   famiglia "Lumi": stesse barre, impostazioni, aggiornamenti, benvenuto, novità, colori di
   famiglia). Vedi `claude/famiglia-lumi.md` nel progetto.
6. Leo preferisce **più cose in un commit unico**, così le prova insieme.
7. **VERIFICA VISIVA prima di dire "fatto"** (Leo si è arrabbiato perché uscivano cose sbagliate a
   schermo): ogni modifica dell'interfaccia va guardata davvero (sul PC di Leo con
   `cargo run`, oppure in un ambiente senza schermo con Xvfb + lavapipe, vedi sotto) e va
   ripassato tutto ciò che la parte cambiata tocca (es. striscia → coda agganciata, menu, skin,
   impostazioni), non solo il pezzo chiesto.
8. Commit: messaggi in inglese, chiari. Nessun file con segreti.

## Compilare, provare, pubblicare

- Sul PC di Leo: `cargo run --release -p lumifi`, oppure doppio clic su `Avvia-LumiFi.cmd` (solo sul PC di Leo: i `.cmd` NON vanno in git)
  (git pull + cargo run --release). Prerequisiti: Rust, Git, Visual Studio Build Tools C++.
- Controlli prima di ogni push: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`. La CI (`.github/workflows/ci.yml`) fa questi su Linux a ogni push;
  con `[build]` nel messaggio di commit compila anche Windows.
- **Release**: un commit su `main` con `[release]` nel messaggio fa partire
  `.github/workflows/release.yml`, che crea il tag `v<versione di Cargo.toml>`, compila su
  Windows, fa l'installer NSIS (`packaging/windows/lumifi.nsi`) e pubblica la pre-release.
  Prima: alzare la versione in tutti i `Cargo.toml` (workspace + crates) e aggiungere la voce in
  `crates/app/data/releases.json` (un test controlla che ci sia la voce della versione di Cargo).
  Le note di rilascio sono in italiano, tag `new` / `better` / `fixed`.
- Aggiornamenti: LumiFi controlla le release GitHub; le copie installate scaricano l'installer e
  lo lanciano in silenzio alla chiusura. Su Mac (dalla 0.15.4) scarica il `.dmg`, ne estrae l'app e
  alla chiusura uno script la mette al posto di quella in Applicazioni (come LumiPDF).
- macOS: la release fa anche `LumiFi-macos-arm64.dmg` (dalla CI, firma ad hoc); si apre su un Mac vero, passaggi del primo avvio nel README.

### Profilo di prova su Windows

`LUMIFI_PROFILE=<cartella>` fa usare a LumiFi quella cartella per impostazioni, dati e cache: un
LumiFi separato che non tocca quello di Leo (né il suo account Spotify). Si avvia
`target\preview\lumifi.exe` con la variabile impostata e si fotografa con PrintWindow; i clic si
mandano alla finestra con PostMessage (coordinate dell'area client), senza muovere il mouse di Leo.
La finestra compare comunque sullo schermo di Leo: avvisarlo.

### Vedere l'app senza schermo (Linux)

LumiFi (gpui) gira anche su Linux senza schermo: Xvfb + Vulkan software (lavapipe).
Senza window manager gpui non vede le finestre diventare visibili: bisogna rimapparle.

```bash
Xvfb :99 -screen 0 1600x1000x24 &
export DISPLAY=:99 WAYLAND_DISPLAY= VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
       XDG_RUNTIME_DIR=/tmp/xdg HOME=/tmp/lfhome   # profilo di prova separato
target/debug/lumifi &
sleep 4; for w in $(xdotool search --name ""); do xdotool windowunmap $w; xdotool windowmap $w; done
sleep 3; import -window root /tmp/shot.png
```

Profilo di prova: `$HOME/.config/LumiFi/settings.json` (tema, `start_with: "Mini"`,
`welcome_done: true`, cartelle), `$HOME/.local/share/LumiFi/session.json` (coda da riprendere),
`$HOME/.asoundrc` con `pcm.!default { type null }` per avere un'uscita audio muta. Brani di prova
con copertina: `ffmpeg -f lavfi -i sine=... -i cover.png -map 0 -map 1 -c:v mjpeg
-disposition:v attached_pic -metadata title=... out.mp3`.
La forma delle finestre (SetWindowRgn) è solo Windows: lì va guardata sul PC di Leo.

## Com'è fatto

Rust, workspace con tre crate. UI con **gpui 0.2.2** (copia nostra in `patches/gpui-0.2.2`: angoli con la
curva di Apple, cambiati negli shader di Windows, Mac e Linux).

- `crates/engine` — motore audio: Symphonia (decodifica), cpal (uscita sempre aperta), rtrb.
  `engine.rs`: thread di decodifica, gapless, **crossfade** (equal-power, impostazione 0–12 s),
  ReplayGain, timeline dei brani; `dsp.rs`: EQ parametrico biquad + ricampionatore sinc nostro;
  `source.rs`: file locali e sorgenti remote (Spotify) via `set_remote_opener`; `spectrum.rs`.
- `crates/cli` — `lumifi-cli`, prove del motore.
- `crates/app` — l'app (`lumifi`).
  - `main.rs` avvio; `settings.rs` impostazioni (JSON in config dir) e `Paths`; `playback.rs`
    (entity Playback: coda, motore, Spotify Connect remoto, precarica 3 brani Spotify avanti);
    `queue.rs` (shuffle nostro); `history.rs` (cronologia); `actions.rs` (azioni e scorciatoie);
    `windows.rs` (libreria ↔ mini player, EQ, finestre); `platform.rs` (Windows: forma finestra,
    trascinamento, area di lavoro); `taskbar.rs` (pulsanti nella miniatura della barra di
    Windows, COM ITaskbarList3); `i18n.rs` + `data/en.json` (traduzioni: `t("italiano")`,
    `crate::tr!("it {x}", "en {x}", ...)`); `theme.rs` + `themes.rs` (temi libreria, accento,
    `.lumitheme`, contrasto WCAG); font: famiglia Helvetica (Mac: Helvetica Neue di sistema;
    Windows: TeX Gyre Heros incluso, licenza GUST).
  - `library_window/` la libreria: `mod.rs` (finestra, intestazione, player a pillola, menu dei
    brani, `heard()` = brano sentito anche su Connect), `sidebar.rs`, `home_page.rs` (Home come
    Spotify), `spotify_pages.rs`, `spotify_nav.rs`, `pages.rs` (Brani, Cerca con pagina iniziale,
    cartelle), `queue_panel.rs` (Coda/Cronologia), `sp_editor.rs` (dettagli playlist Spotify),
    `devices_menu.rs` (Connect), `glow.rs` (colore della copertina: colori più vivi, due ai lati,
    immagine sfocata calcolata una volta per brano + dissolvenza 0,5 s; `colours()` per i
    gradienti), `overlays.rs` (benvenuto, aggiornamenti).
  - `mini_player.rs` il mini player = **striscia 560×72** con angoli da 24 (`STRIP_RADIUS`, come la barra del player); il vecchio
    quadrato è diventato la skin inclusa `skins/quadrato`. `mini_menu.rs` (menu tasto destro e
    menu "⋯"), `strip_queue.rs` (coda agganciata alla striscia — DA RIFARE), `eq_panel.rs`.
  - Skin: `skin.rs` (formato `.lumiskin` = zip con `skin.json`, vedi `docs/SKINS.md`;
    installazione, skin incluse), `skin_view.rs` (disegno), `skin_doc.rs` + `skin_editor.rs`
    (editor visuale).
  - `spotify/` (librespot-core 0.8 patchato in `patches/`): `core.rs` sessione, `stream.rs`
    (apertura brani, `prepare`), `internal.rs`, `catalog.rs`, `home.rs` (casita, ricerca
    searchview, recently-played), `playlists.rs` (gestione playlist), `connect.rs` (Spotify
    Connect, dealer + connect-state), `soloist.rs` (lettore ufficiale di Spotify per gli account
    bloccati; guida in `library_window/soloist_guide.rs`), `mod.rs`.
  - `lyrics.rs` (LRC, anche con i tempi per parola), `updates.rs`, `whatsnew.rs`, `widgets.rs`,
    `text_input.rs`.

## Stato (30 dicembre 2026)

Ultima release: **Beta 0.17** (`v0.17.0-beta`, "sistemare"; tutto in fondo a `docs/SPECIFICHE.md`): coda e cronologia in una lista sola (`queue_list.rs`), Jam in un riquadro suo e anche con Soloist, sei lingue (`tr!` vuole sei testi), tema personalizzato e modalità prestazioni, curve di Apple (gpui in `patches/`), scorrimento più fluido. Da provare: Jam e Soloist con Giulio, curve su un Mac vero, Home di Spotify nelle altre lingue. Prossima: 0.18 (editor delle skin, tag e copertine, brani consigliati).

Prima: **Beta 0.16** (`v0.16.0-beta`, pulizia; tutto in `docs/SPECIFICHE.md`): risultati veloci sotto la ricerca (`library_window/search_suggest.rs`), Invio apre tutti i risultati, indietro torna alla ricerca; pausa da sola spostandosi nei brani Spotify (`seek_to` mentre il brano si riapriva); un solo LumiFi (`handoff.rs`: la seconda copia lascia `lumifi://show` e si chiude); il bianco è un colore nell'algoritmo (`glow::Tone::White`, niente più player chiaro a parte); alone dell'accento attorno al play (`widgets::accent_halo`); zoom della libreria (`zoom.rs`: nella libreria `px()` è in rem, `settings.zoom`, Ctrl +/−/0); scorrimento con la rotella premuta (`library_window/autoscroll.rs`, le aree scorrevoli si registrano con `autoscroll::shown/keyed`).

Prima: **Beta 0.15.4** (`v0.15.4-beta`): aggiornamento automatico anche su Mac (`updates.rs`, modulo `mac`; non ancora provato su un Mac vero); la barra del player prende i colori della copertina come la striscia (disattivabile, `bar_colour`); con copertine bianche o grigio chiaro il player (barra, striscia, coda) diventa chiaro con sfumatura bianca (`glow::light_now`, `Theme::for_player`, `LIGHT_BASE`); visto a schermo su Windows. Prima, 0.15.3: la striscia e il player seguono Soloist (brano, comandi subito, volume), tasti multimediali del Mac (`media_keys.rs`). Da provare sul Mac con l'account bloccato. Prima, 0.15.2: barra del player davvero al centro. Prima, 0.15.1: Soloist per gli account bloccati, benvenuto nuovo, correzioni Mac. Visti a schermo su Windows (benvenuto, guida di Soloist con stati finti, player, striscia, coda, menu); da provare: Soloist vero con un account bloccato e tutto il Mac.

Prima: **Beta 0.14** (`v0.14.0-beta`): Jam, prima versione Mac (dmg), Connect ed editor delle skin corretti, play sulla coda col mouse. Dettagli e cose da provare in fondo a `docs/SPECIFICHE.md`.
Prima: 0.13: striscia rifatta e simmetrica, coda agganciata nuova (clic sul titolo), menu del tasto destro compatto. Prima: 0.12, che conteneva: colore della copertina vivace,
striscia nuova a pillola (C2), quadrato → skin "Quadrato", skin con immagini animate e più skin
installabili, precarica 3 brani Spotify, menu del mini player corretto.
Prima: 0.11 (inglese, crossfade, pulsanti nella barra di Windows, Helvetica, testi con tempi per
parola, pagina Cerca, Connect: coda ed evidenziato seguono il dispositivo).

Design: canvas https://claude.ai/artifact/UM5qc9ZVQKbRKB7Dyq6f7y (revamp della libreria
"B · Copertina", font, striscia: versioni A/B/C/D e "C · casuale, ripeti, EQ": scelta **C2**).

## Lista aperta dopo la 0.13 (i punti 1–3 sono fatti nella 0.13)

1. **Coda agganciata alla striscia da rifare** (dimenticata nella 0.12): stile della pillola e
   della coda della libreria — angoli tondi, staccata dalla striscia, colori della copertina
   dietro, righe tonde da 56, tab Coda/Cronologia, niente ▴ nell'angolo.
2. Coda: "17 brani · 0 min" → la durata totale non conta i brani Spotify.
3. Striscia: **copertina quadrata** (serve `.rounded_full()` sull'`img` stesso, non solo sul
   contenitore); **mezzaluna scura** a sinistra = sfondo della finestra sotto la pillola (mettere
   il gradiente sul contenitore principale); il titolo che scorre è tagliato di netto a sinistra
   (sfumare i bordi).
4. **Editor delle skin**: Leo dice "innumerevoli bug" ma non li ha ancora elencati → chiederli,
   poi giro completo (creare, spostare/ridimensionare, annulla/ripeti, salvare, esportare,
   anteprima, cambio misura vs forma).
5. **Spotify Connect "a volte bugga"**: chiedere a Leo quando (passaggio PC ↔ Alexa/telefono,
   comandi mentre suona altrove, brano mostrato diverso da quello sentito).
6. Da confermare sul PC di Leo dalla 0.12: forma a pillola su Windows, cassetta `turtle_cassette`
   che gira e non viene tagliata, colori vivaci.
7. Idee aperte: immagine di riserva per la copertina nelle skin; volume nel menu "⋯" della
   striscia (oggi solo rotella); colore della copertina anche nelle skin.

Roadmap verso la 1.0 (13/12): 0.16 pulizia (bug libreria e ricerca, pausa andando avanti, una sola
copia, bianco della copertina + alone dell'accento, zoom, rotella premuta) → 0.17 musica sul computer
(tag e copertine, associazioni file, editor delle skin) → 0.18 extra Mac (Isola, barra dei menu,
Homebrew) → 0.19 altri servizi → 0.20 Jam completa → candidata → 1.0. Dettagli in `docs/SPECIFICHE.md`.

## Cose utili da sapere

- Spotify: tutto passa dai servizi interni della sessione librespot (niente Web API: quota
  esaurita). Alcuni account nuovi ricevono "audio key" rifiutata (problema noto di librespot):
  per loro c'è Soloist (guida dentro LumiFi), o in mancanza l'app Spotify comandata via Connect.
- Endpoint interni usati: casita home, searchview v3 (header `app-platform: Linux`),
  recently-played, user-profile-view, playlist/v2 changes, rootlist changes, image-upload,
  connect-state (command / transfer / volume). Riferimento: progetto Sonora (GPL-3.0).
- gpui: le immagini animate (GIF/WebP) si animano solo se l'elemento `img` ha un `.id()`;
  `App::dispatch_action` va alla finestra attiva (da un popup che si chiude si perde: chiamare le
  funzioni direttamente con `cx.defer`); su X11 senza window manager vedi sopra.
- Windows: niente interfacce COM in windows-sys → tabella delle funzioni a mano (vedi
  `taskbar.rs`); `#[allow(unsafe_code)]` solo nei moduli Windows.
