# Skin del mini player

Una skin cambia l'aspetto del mini player di LumiFi. È un'aggiunta: la striscia e il quadrato
di LumiFi restano sempre lì, e se una skin non si carica LumiFi torna da solo al suo player.

Una skin è **solo una descrizione** (un file JSON e delle immagini): niente programmi, quindi
installare una skin presa da internet non può fare danni.

## Il file `.lumiskin`

Un `.lumiskin` è un normale **zip** rinominato. Dentro:

| File | Cosa contiene |
| --- | --- |
| `skin.json` | La misura del player e dove va ogni pezzo (obbligatorio) |
| immagini | PNG, SVG, JPG, WebP o GIF, usate da `skin.json` |
| font | `.ttf` o `.otf`, se la skin usa un carattere suo |
| `preview.png` | L'anteprima mostrata in Impostazioni › Aspetto (consigliata, circa 340×124) |

I file possono stare anche in una cartella dentro lo zip (succede comprimendo la cartella
intera): LumiFi la riconosce. Limiti: 200 file, 8 MB per file, 50 MB in tutto.

**Installare:** trascina il file `.lumiskin` su LumiFi, oppure Impostazioni › Aspetto › Skin
del mini player › *Installa skin…*. Una skin con lo stesso nome di una già installata la
aggiorna.

## Fare una skin: l'editor

Impostazioni › Aspetto › Skin del mini player › **Crea nuova skin** apre l'editor su una skin
nuova (una copia dell'esempio in `Documenti\LumiFi Skin\`). Una skin già installata si apre con
**Modifica**.

- **A sinistra** gli elementi: in alto quelli davanti. Sull'elemento scelto: avanti, indietro,
  duplica, elimina. "+ Aggiungi elemento" ne mette uno nuovo al centro.
- **Al centro** la skin: un elemento si sposta trascinandolo e si ridimensiona dal quadratino
  nell'angolo; le guide rosa lo agganciano ai bordi e ai centri degli altri e della skin (Alt
  mentre trascini: senza calamita). Le frecce spostano di 1 punto, con Maiusc di 10. "A riposo" e
  "Col mouse sopra" mostrano la skin nei due stati.
- **A destra** le impostazioni dell'elemento scelto (o della skin, se non ne è scelto nessuno):
  colori con la tavolozza della famiglia Lumi, font, azioni dei pulsanti, immagini.
- **Immagini e font** si possono trascinare dentro la finestra: vengono copiati nella skin.
- Ctrl+Z / Ctrl+Y annullano e ripetono, Ctrl+D duplica, Canc elimina.
- Ogni modifica è salvata subito, e con **Anteprima sul mini player** il mini player vero mostra la
  skin mentre la fai, con la musica che suona.
- **Usa questa skin** la installa e la mette sul mini player; **Esporta .lumiskin…** crea il file
  da condividere, con l'anteprima disegnata da sola.

## Fare una skin a mano: la modalità creatore

Chi preferisce scrivere `skin.json`:

1. Impostazioni › Aspetto › *Aggiungi la skin d'esempio*, poi *Apri la cartella delle skin* e
   copia la cartella `esempio` dove vuoi, con un altro nome.
2. *Modalità creatore* › *Scegli cartella…* e scegli la tua copia.
3. Modifica `skin.json` e le immagini con il programma che preferisci. A ogni salvataggio LumiFi
   ricarica la skin; se qualcosa non va, sul mini player compare in rosso **dove e perché**
   (per esempio `elements[3] (title): "colour" non esiste, forse "color"?`), mentre resta
   visibile l'ultima versione che funzionava.
4. Quando è pronta, comprimi la cartella in uno zip e rinominalo in `nome.lumiskin`.

## Le misure

Tutto è in **punti** al 100%: LumiFi ingrandisce e rimpicciolisce la skin con le dimensioni del
menu del tasto destro (50–150%). Le posizioni partono dall'angolo in alto a sinistra.
Per immagini nitide a ogni dimensione usa SVG, oppure PNG grandi il doppio della misura in cui
li metti.

## `skin.json`

```json
{
  "format": 1,
  "name": "La mia skin",
  "author": "Il tuo nome",
  "version": "1.0",
  "size": [340, 124],
  "corner_radius": 14,
  "background": "#141416",
  "font": "VT323",
  "fonts": ["VT323.ttf"],
  "elements": [ … ]
}
```

| Campo | Obbligatorio | Cosa fa |
| --- | --- | --- |
| `format` | sì | Sempre `1` per ora |
| `name` | sì | Il nome mostrato nelle impostazioni |
| `author`, `version` | no | Mostrati sotto il nome |
| `size` | sì | `[larghezza, altezza]`, tra 40 e 1600 punti |
| `corner_radius` | no | Angoli arrotondati (su Windows le finestre restano squadrate) |
| `shape` | no | La forma della finestra: `"rect"` (normale), `"ellipse"`, `{ "polygon": [[x, y], …] }` (da 3 a 128 punti, in punti della skin) o `{ "mask": "forma.png" }` (un PNG grande come la skin: dove è trasparente si vede il desktop e i clic passano sotto) |
| `background` | no | Un colore, oppure `{ "color": "#…", "image": "sfondo.png" }` |
| `font` | no | Il carattere di tutti i testi (nome della famiglia) |
| `fonts` | no | File di font da caricare, es. `["MioFont.ttf"]` |
| `elements` | sì | La lista dei pezzi del player, disegnati nell'ordine (i successivi sopra) |

**Colori:** `"#rgb"`, `"#rrggbb"` o `"#rrggbbaa"` (le ultime due cifre sono la trasparenza:
`"#ffffff1a"` è bianco al 10%).

Premendo su un punto vuoto della skin la finestra si sposta; il tasto destro apre il menu di
LumiFi; la rotella del mouse cambia il volume. Sono sempre attivi, in ogni skin.

## Gli elementi

Ogni elemento ha `type` e `at` (`[x, y]`), più alcuni campi comuni:

| Campo | Cosa fa |
| --- | --- |
| `size` | `[larghezza, altezza]` (oppure `width` e `height` separati) |
| `show` | Quando si vede: `always` (predefinito), `hover` (col mouse sopra), `rest` (senza mouse), `playing`, `paused` |
| `opacity` | Da 0 a 1 |

### `cover` — la copertina

`size` obbligatoria. `radius` per gli angoli. Clic: torna alla libreria; trascinandola sposta
la finestra.

### Testi: `title`, `artist`, `album`, `title_artist`, `text`, `time`

`width` obbligatoria.

| Campo | Cosa fa |
| --- | --- |
| `font_size` | In punti (predefinito 13) |
| `color` | Colore del testo |
| `weight` | `regular`, `medium`, `semibold`, `bold` |
| `align` | `left`, `center`, `right` |
| `font` | Un carattere diverso per questo testo |
| `scroll` | `true`: se non ci sta, scorre (all'inizio del brano e col mouse sopra) |
| `uppercase` | `true`: tutto maiuscolo |
| `text` | Solo per `text`: il testo fisso |
| `mode` | Solo per `time`: `elapsed`, `remaining`, `total`, `both` ("1:42 / 4:09") |

`title_artist` è "Titolo · Artista" come nella striscia. Un clic su un `time` `elapsed` o
`remaining` scambia tempo passato e tempo che manca.

### `progress` e `volume` — le barre

`width` obbligatoria. Si trascinano.

| Campo | Cosa fa |
| --- | --- |
| `track`, `fill` | Colore della barra e della parte piena |
| `thickness` | Spessore in punti (predefinito 4) |
| `radius` | Angoli della barra |
| `knob_size`, `knob_color` | La pallina (compare se metti uno dei due, o `"knob": true`) |
| `knob_image` | La pallina come immagine |
| `track_image`, `fill_image` | La barra come immagini (la parte piena viene tagliata, non schiacciata) |

### `button` — i pulsanti

`size` e `action` obbligatori, più `image` o `icon`.

| Azione | Cosa fa | Acceso quando |
| --- | --- | --- |
| `play_pause` | Suona / pausa | sta suonando |
| `previous`, `next` | Brano precedente / successivo | |
| `shuffle` | Casuale | casuale attivo |
| `repeat` | Ripeti: no → tutto → uno | ripeti attivo |
| `mute` | Muto | muto |
| `library` | Torna alla libreria | |
| `settings` | Impostazioni | |
| `equalizer` | Apre/chiude l'equalizzatore | finestra aperta |
| `menu` | Il menu del mini player | |
| `pin` | Sempre in primo piano | attivo |
| `quit` | Chiude LumiFi | |

| Campo | Cosa fa |
| --- | --- |
| `image` | L'immagine del pulsante |
| `image_on` | Al posto di `image` quando è acceso (per `play_pause`: mentre suona, quindi la pausa) |
| `image_hover`, `image_pressed` | Col mouse sopra / premuto |
| `icon` | Un'icona di LumiFi al posto delle immagini (vedi sotto) |
| `icon_size` | Misura dell'icona (predefinito 14) |
| `color`, `color_on` | Colore dell'icona, spento e acceso |
| `background`, `background_hover` | Sfondo del pulsante |
| `radius` | Angoli dello sfondo |

Con le icone, `play` diventa da sola `pause` mentre suona, `repeat` diventa `repeat-one` e
`volume` diventa `volume-off` quando serve.

**Icone:** `play`, `pause`, `previous`, `next`, `shuffle`, `repeat`, `repeat-one`, `volume`,
`volume-off`, `expand`, `settings`, `eq`, `queue`, `pin`, `close`, `heart`, `heart-filled`,
`waves`, `more`.

### `image`

`size` e `src` obbligatori; `radius` per gli angoli. Le immagini non ricevono clic: premendoci
sopra si sposta la finestra.

### `rect` — un rettangolo

`size` obbligatoria. `color`, `border` (spessore), `border_color`, `radius`.

### `spectrum` — le barrette che ballano

`size` obbligatoria. `bars` (2–128, predefinito 24), `color`, `gap` tra le barre, `radius`.
Si muovono con la musica (lo spettro di quello che suona); da ferme restano basse.

## Le versioni del formato

`"format": 1` è questo. Le versioni future di LumiFi aggiungeranno elementi e campi senza
togliere niente: una skin di oggi funzionerà anche domani. Una skin fatta per un formato più
nuovo chiede di aggiornare LumiFi.
