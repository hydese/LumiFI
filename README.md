<div align="center">

# LumiFi

**Un music player piccolo, leggero e in alta qualità per macOS e Windows.**<br />
Un music player piccolo e leggero, con audio lossless in alta qualità.

[![CI](https://github.com/hydese/lumifi/actions/workflows/ci.yml/badge.svg)](https://github.com/hydese/lumifi/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPL%20v3-3d6bf0)](LICENSE)

</div>

> [!NOTE]
> LumiFi è in beta (Beta 0.15.2). Ci sono Spotify (account Premium), la libreria del computer, le
> playlist, la ricerca unica, i testi, il mini player con le skin, l'equalizzatore e la
> riproduzione senza pause. Le beta si aggiornano da sole; la release vera è la 1.0.

## L'idea

- 🎧 **Alta qualità.** FLAC, ALAC, WAV, AIFF, MP3, AAC, Vorbis e Opus, anche hi-res. Il
  dispositivo audio passa alla frequenza del brano, così il suono arriva al DAC senza ritocchi;
  se non può, un ricampionatore di alta qualità fa la conversione. Niente pause tra un brano e
  l'altro (gapless) e volume uniforme con ReplayGain, se lo vuoi.
- 🪶 **Leggero.** Scritto in Rust, poca memoria e avvio istantaneo.
- 🟦 **Piccolo quando serve.** Un mini player che sta in un angolo dello schermo, come il
  vecchio Winamp, e si apre in una libreria completa quando vuoi cercare e organizzare.
- 🎚️ **Equalizzatore vero.** Dieci bande, bass boost e gain, preamplificazione automatica
  (niente clipping), preset pronti e tuoi, salvato per ogni uscita audio; si apre anche in una
  finestra sua. La curva parametrica e i profili AutoEq arrivano dopo.
- 🟢 **Spotify dentro.** Accedi con il tuo account Premium: brani che ti piacciono, playlist,
  album e artisti in cima alla libreria, suonati dal motore di LumiFi (320 kbps, con
  equalizzatore e gapless), nella stessa coda dei tuoi file. Usa
  [librespot](https://github.com/librespot-org/librespot): non è un client ufficiale.

## Provare LumiFi

### Windows

1. Dalla pagina [Releases](https://github.com/hydese/LumiFI/releases) scarica
   **`LumiFi-Setup-windows-x64.exe`**.
2. Aprilo: si installa per il tuo utente, senza permessi da amministratore. Se Windows dice
   **"PC protetto da Windows"** (l'installer non è ancora firmato), scegli
   **Ulteriori informazioni › Esegui comunque**.
3. Fatto: da qui in poi LumiFi si aggiorna da solo.

### Mac

Per i Mac con Apple Silicon, da macOS 13 in su.

1. Dalla pagina [Releases](https://github.com/hydese/LumiFI/releases) scarica
   **`LumiFi-macos-arm64.dmg`**, aprilo e trascina LumiFi in Applicazioni.
2. Apri LumiFi. Non è firmato da Apple, quindi la prima volta il Mac dice che non può
   verificarlo: premi **Fine**.
3. Vai in **Impostazioni di Sistema › Privacy e sicurezza**, scorri in basso, premi
   **Apri comunque** e conferma con il Touch ID o la password del Mac.

Serve solo la prima volta. Poi LumiFi si aggiorna da solo, come su Windows (dalla Beta 0.15.4;
chi ha una versione precedente la scarica da qui un'ultima volta).

> [!TIP]
> **L'icona è nel Dock ma non si apre nessuna finestra?** La conferma non è arrivata in fondo.
> Chiudi LumiFi (tasto destro sull'icona nel Dock › Uscita forzata), riaprilo e ripeti il punto 3.
> Su un Mac con macOS 27 la conferma con la password si bloccava e quella con il **Touch ID** ha
> funzionato.

### Se Spotify non suona

Spotify non lascia suonare alcuni account dentro programmi come LumiFi, anche con Premium. In quel
caso LumiFi apre una guida e usa **Soloist**, il lettore ufficiale di Spotify (Windows e Mac Apple
Silicon):

1. Crei la tua chiave sulla [pagina di Spotify](https://developer.spotify.com/dashboard/soloist).
2. La incolli in LumiFi, che scarica Soloist da Spotify.
3. Scegli una volta «LumiFi Soloist» tra i dispositivi nell'app Spotify.

La guida è anche in **Impostazioni › Servizi**. Con Soloist i brani Spotify non passano
dall'equalizzatore e dalla dissolvenza di LumiFi e non si sentono nei Jam.

### Compilarlo

Serve [Rust](https://rustup.rs):

```sh
cargo run --release -p lumifi                      # si apre sulla libreria
cargo run --release -p lumifi -- ~/Music/Album     # parte subito con una cartella o dei file
```

| Tasto | Cosa fa |
| --- | --- |
| Spazio | Riproduci / pausa |
| → / ← | Brano successivo / precedente |
| Maiusc + → / ← | Avanti / indietro di 10 secondi |
| ↑ / ↓ e rotella | Volume |
| M | Silenzia |
| S / R | Casuale / ripeti (tutto, un brano) |
| T | Mini player sempre in primo piano |
| ⌘L / Ctrl+L | Libreria ⇄ mini player |
| ⌘, / Ctrl+, | Impostazioni |
| ⌘F / Ctrl+F | Cerca brani, artisti, album e playlist (Invio suona il primo, Esc chiude) |
| ⌘O / Ctrl+O | Apri file o cartelle |
| ⌘/Ctrl+clic, Maiusc+clic | Seleziona più brani (poi tasto destro: playlist, coda, Preferiti) |
| ⌘A / Ctrl+A, Esc | Seleziona tutti i brani della pagina / togli la selezione |

LumiFi si apre sulla **libreria**: album, artisti, brani e playlist, con la ricerca in alto e
la barra di riproduzione in basso. Un clic su un brano lo suona, un altro clic lo mette in
pausa; il tasto destro (o il pulsante ⋯ sulla riga) su brani e album li aggiunge alla coda o
a una playlist. Il cuore su ogni riga li mette nei Preferiti. In Brani, negli album e nelle
playlist il ▶ tondo suona tutto e l'icona accanto lo mescola. Lo shuffle è casuale davvero
(ogni ordine ha la stessa probabilità) e, quando l'album o la playlist finisce, continua con
brani a caso dalla libreria; la coda mostra i prossimi 50. In basso a destra si aprono la **coda** e **In riproduzione**, con i
**testi sincronizzati** (da un file .lrc accanto al brano, dai tag, oppure da
[LRCLIB](https://lrclib.net)).

Il pulsante **mini player** nella barra in basso (o Ctrl+L) la sostituisce con il mini
player, a **striscia** o **quadrato**; un clic sulla copertina riporta alla libreria. Il mini
player si sposta trascinandolo da un punto libero; con il **tasto destro** si sceglie la
dimensione (striscia 75–150%, quadrato 50–150%: al 50% resta solo la copertina, con i comandi
al passaggio del mouse), la posizione (libera o agganciata in alto
o in basso), la forma e "sempre in primo piano". La musica non si ferma quando cambi finestra,
e all'avvio LumiFi riprende dall'ultimo brano, in pausa.

Un clic sul logo LumiFi (o sull'ingranaggio) apre le **Impostazioni**, fatte come quelle di
LumiPDF: Generale, Aspetto,
Audio (anche la scelta dell'uscita), Libreria, Equalizzatore, Servizi, Informazioni. Quello che
non c'è ancora è segnato "In arrivo". All'avvio LumiFi controlla se su GitHub c'è una versione
nuova e, se sì, mostra il pulsante **Aggiorna**. Le playlist sono file .m3u8 nella cartella dei
dati di LumiFi, apribili anche da altri player.

La libreria legge la cartella Musica del sistema; altre cartelle si aggiungono dalle
Impostazioni. LumiFi tiene le sue cose in:

| | Windows | macOS |
| --- | --- | --- |
| Impostazioni | `%APPDATA%\LumiFi\settings.json` | `~/Library/Application Support/LumiFi/` |
| Libreria | `%LOCALAPPDATA%\LumiFi\library.db` | `~/Library/Application Support/LumiFi/` |
| Copertine | `%LOCALAPPDATA%\LumiFi\covers` | `~/Library/Caches/LumiFi/covers` |

### Il motore da riga di comando

```sh
cargo run --release -p lumifi-cli -- info  "brano.flac"
cargo run --release -p lumifi-cli -- play  "brano.flac" --volume 60
cargo run --release -p lumifi-cli -- devices
```

## Struttura

| Cartella | Contenuto |
| --- | --- |
| `crates/app` | l'app LumiFi (interfaccia in [gpui](https://gpui.rs)) |
| `crates/engine` | il motore audio: decodifica (Symphonia), uscita sempre aperta (cpal), gapless, ricampionatore, equalizzatore, ReplayGain |
| `crates/cli` | `lumifi-cli`, per provare il motore da terminale |
| `packaging/` | come si impacchetta l'app per macOS |
| `patches/` | dipendenze corrette in locale (vedi il README lì dentro) |

## Roadmap

1. **v0.1 — Fondamenta:** motore, CI e release per macOS e Windows.
2. **v0.2 — Mini player:** musica locale, coda.
3. **v0.3 — Libreria e interfaccia:** app completa, scansione delle cartelle, album e artisti,
   impostazioni, playlist, ricerca, testi sincronizzati.
4. **v0.6 — Qualità ed EQ:** uscita sempre aperta, gapless, ricampionatore, ReplayGain,
   equalizzatore a 10 bande e parametrico con import AutoEq, striscia con la coda attaccata,
   coda da trascinare, una playlist per cartella, aspetto identico a LumiPDF. La modalità
   esclusiva arriva quando cpal la supporterà.
5. **v0.7 — Skin:** skin del mini player (file `.lumiskin`, vedi
   [docs/SKINS.md](docs/SKINS.md)) con modalità creatore ed editor.
6. **Beta 0.8 — Spotify:** accesso Premium, libreria Spotify, coda e ricerca uniche,
   aggiornamenti automatici; poi temi della libreria e LumiFi come dispositivo Spotify Connect.
7. **v0.9–0.12:** inglese e funzioni locali, Mac e installer, altri servizi (YouTube Music,
   SoundCloud, Apple Music, Last.fm), Jam per ascoltare insieme.
8. **v1.0:** la release, con tutto quanto sopra.

## Licenza

LumiFi è software libero, distribuito con la [GNU General Public License v3](LICENSE) o
successiva.

Il carattere dell'interfaccia è della famiglia Helvetica: su macOS Helvetica Neue del sistema,
altrove [TeX Gyre Heros](https://www.gust.org.pl/projects/e-foundry/tex-gyre) (GUST Font License,
`crates/app/assets/fonts/GUST-FONT-LICENSE.txt`).

LumiFi non è affiliato a Spotify, Apple o Google.

Dedicato a mio babbo, Giuliano.
