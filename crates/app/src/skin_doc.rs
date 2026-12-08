//! The skin editor's document: `skin.json` kept as JSON (so nothing the editor does not know
//! is lost), with what the editor needs around it: the fields each element has, reading and
//! writing positions and sizes, new elements, snapping, and the picture for `preview.png`.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::skin::{Element, Kind, Skin};

/// What kind of control a field gets in the inspector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldKind {
    Number { min: f32, max: f32, step: f32 },
    Color,
    Text,
    Bool,
    Choice(&'static [(&'static str, &'static str)]),
    Image,
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
}

const fn num(key: &'static str, label: &'static str, min: f32, max: f32, step: f32) -> Field {
    Field {
        key,
        label,
        kind: FieldKind::Number { min, max, step },
    }
}
const fn color(key: &'static str, label: &'static str) -> Field {
    Field {
        key,
        label,
        kind: FieldKind::Color,
    }
}
const fn image(key: &'static str, label: &'static str) -> Field {
    Field {
        key,
        label,
        kind: FieldKind::Image,
    }
}

pub const SHOW: &[(&str, &str)] = &[
    ("always", "Sempre"),
    ("hover", "Col mouse sopra"),
    ("rest", "Senza mouse"),
    ("playing", "Mentre suona"),
    ("paused", "In pausa"),
];
const WEIGHTS: &[(&str, &str)] = &[
    ("regular", "Normale"),
    ("medium", "Medio"),
    ("semibold", "Semigrassetto"),
    ("bold", "Grassetto"),
];
const ALIGN: &[(&str, &str)] = &[
    ("left", "Sinistra"),
    ("center", "Centro"),
    ("right", "Destra"),
];
const TIME: &[(&str, &str)] = &[
    ("elapsed", "Passato"),
    ("remaining", "Che manca"),
    ("total", "Durata"),
    ("both", "Passato / durata"),
];
pub const ACTIONS: &[(&str, &str)] = &[
    ("play_pause", "Suona / pausa"),
    ("previous", "Precedente"),
    ("next", "Successivo"),
    ("shuffle", "Casuale"),
    ("repeat", "Ripeti"),
    ("mute", "Muto"),
    ("library", "Libreria"),
    ("settings", "Impostazioni"),
    ("equalizer", "Equalizzatore"),
    ("menu", "Menu"),
    ("pin", "Sempre in primo piano"),
    ("quit", "Chiudi LumiFi"),
];
pub const ICON_CHOICES: &[(&str, &str)] = &[
    ("", "Nessuna"),
    ("play", "play"),
    ("pause", "pause"),
    ("previous", "previous"),
    ("next", "next"),
    ("shuffle", "shuffle"),
    ("repeat", "repeat"),
    ("repeat-one", "repeat-one"),
    ("volume", "volume"),
    ("volume-off", "volume-off"),
    ("expand", "expand"),
    ("settings", "settings"),
    ("eq", "eq"),
    ("queue", "queue"),
    ("pin", "pin"),
    ("close", "close"),
    ("heart", "heart"),
    ("heart-filled", "heart-filled"),
    ("waves", "waves"),
    ("more", "more"),
];

/// Every element type, with its name in the editor.
pub const TYPES: &[(&str, &str)] = &[
    ("cover", "Copertina"),
    ("title", "Titolo"),
    ("artist", "Artista"),
    ("album", "Album"),
    ("title_artist", "Titolo · artista"),
    ("text", "Testo"),
    ("time", "Tempo"),
    ("progress", "Barra del brano"),
    ("volume", "Volume"),
    ("button", "Pulsante"),
    ("image", "Immagine"),
    ("rect", "Rettangolo"),
    ("spectrum", "Spettro"),
];

pub fn type_label(kind: &str) -> &'static str {
    TYPES
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, l)| *l)
        .unwrap_or("Elemento")
}

/// The element's name in the list: its type, and what makes it recognisable.
pub fn element_label(element: &Value) -> String {
    let kind = element.get("type").and_then(Value::as_str).unwrap_or("");
    let base = crate::i18n::t(type_label(kind));
    match kind {
        "button" => {
            let action = element.get("action").and_then(Value::as_str).unwrap_or("");
            let name = ACTIONS
                .iter()
                .find(|(a, _)| *a == action)
                .map(|(_, l)| crate::i18n::t(l))
                .unwrap_or(action);
            format!("{base}: {name}")
        }
        "text" => format!(
            "{base}: {}",
            element.get("text").and_then(Value::as_str).unwrap_or("")
        ),
        "time" => {
            let mode = element
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("elapsed");
            let name = TIME
                .iter()
                .find(|(m, _)| *m == mode)
                .map(|(_, l)| crate::i18n::t(l))
                .unwrap_or(mode);
            format!("{base}: {}", name.to_lowercase())
        }
        "image" => format!(
            "{base}: {}",
            element.get("src").and_then(Value::as_str).unwrap_or("")
        ),
        _ => base.to_owned(),
    }
}

/// Text elements need only a width; boxes need a width and a height.
pub fn uses_box(kind: &str) -> bool {
    matches!(kind, "cover" | "button" | "image" | "rect" | "spectrum")
}

/// Where a `skin.json` that can't be read is kept before the editor writes over it.
pub const BACKUP: &str = "skin.backup.json";

/// The document with every element that can't be read replaced by a red box in its place.
pub fn mark_broken(doc: &Value, folder: &Path) -> Value {
    let mut marked = doc.clone();
    let Some(list) = marked.get("elements").and_then(Value::as_array).cloned() else {
        return marked;
    };
    let checked: Vec<Value> = list
        .into_iter()
        .map(|element| {
            let mut alone = doc.clone();
            alone["elements"] = json!([element]);
            if crate::skin::parse(&alone.to_string(), folder).is_ok() {
                return element;
            }
            let of = |key| element.as_object().and_then(|e| number(e, key));
            json!({
                "type": "rect",
                "at": [of("x").unwrap_or(0.0), of("y").unwrap_or(0.0)],
                "size": [of("w").unwrap_or(40.0).max(1.0), of("h").unwrap_or(20.0).max(1.0)],
                "color": "#ed4a4966",
            })
        })
        .collect();
    marked["elements"] = json!(checked);
    marked
}

/// How big a picture goes into the skin: its own size, or less (same proportions) to fit.
pub fn picture_size(path: &Path, skin: (f32, f32)) -> (f64, f64) {
    let (w, h) = image::image_dimensions(path)
        .map(|(w, h)| (f64::from(w.max(1)), f64::from(h.max(1))))
        .unwrap_or((60.0, 60.0));
    let fit = (f64::from(skin.0) / w).min(f64::from(skin.1) / h).min(1.0);
    ((w * fit).round().max(1.0), (h * fit).round().max(1.0))
}

/// The points of the skin's shape, when it is not its whole rectangle (a mask is a picture: none).
pub fn outline(shape: &crate::skin::Shape, size: (f32, f32)) -> Option<Vec<(f32, f32)>> {
    use crate::skin::Shape;
    match shape {
        Shape::Polygon(points) => Some(points.clone()),
        Shape::Ellipse => Some(
            (0..72)
                .map(|i| {
                    let (sin, cos) = (i as f32 / 72.0 * std::f32::consts::TAU).sin_cos();
                    (size.0 / 2.0 * (1.0 + cos), size.1 / 2.0 * (1.0 + sin))
                })
                .collect(),
        ),
        _ => None,
    }
}

/// The skin's own fields (shown when no element is chosen).
pub const SKIN_FIELDS: &[Field] = &[
    Field {
        key: "name",
        label: "Nome",
        kind: FieldKind::Text,
    },
    Field {
        key: "author",
        label: "Autore",
        kind: FieldKind::Text,
    },
    Field {
        key: "version",
        label: "Versione",
        kind: FieldKind::Text,
    },
    num("w", "Larghezza", 40.0, 1600.0, 1.0),
    num("h", "Altezza", 40.0, 1600.0, 1.0),
    num("corner_radius", "Angoli", 0.0, 200.0, 1.0),
    color("background", "Sfondo"),
    image("background_image", "Immagine di sfondo"),
    Field {
        key: "font",
        label: "Font (famiglia)",
        kind: FieldKind::Text,
    },
];

/// An element's fields: position and size, then its own.
pub fn fields(kind: &str) -> Vec<Field> {
    let mut list = vec![
        num("x", "X", -2000.0, 2000.0, 1.0),
        num("y", "Y", -2000.0, 2000.0, 1.0),
    ];
    list.push(num("w", "Larghezza", 1.0, 2000.0, 1.0));
    if uses_box(kind) {
        list.push(num("h", "Altezza", 1.0, 2000.0, 1.0));
    }
    let text = [
        num("font_size", "Grandezza", 4.0, 200.0, 0.5),
        color("color", "Colore"),
        Field {
            key: "weight",
            label: "Peso",
            kind: FieldKind::Choice(WEIGHTS),
        },
        Field {
            key: "align",
            label: "Allineamento",
            kind: FieldKind::Choice(ALIGN),
        },
        Field {
            key: "font",
            label: "Font",
            kind: FieldKind::Text,
        },
        Field {
            key: "scroll",
            label: "Scorre se lungo",
            kind: FieldKind::Bool,
        },
        Field {
            key: "uppercase",
            label: "Maiuscolo",
            kind: FieldKind::Bool,
        },
    ];
    let bar = [
        color("track", "Barra"),
        color("fill", "Parte piena"),
        num("thickness", "Spessore", 1.0, 100.0, 0.5),
        num("radius", "Angoli", 0.0, 100.0, 0.5),
        num("knob_size", "Pallina", 0.0, 100.0, 0.5),
        color("knob_color", "Colore pallina"),
        image("knob_image", "Immagine pallina"),
        image("track_image", "Immagine barra"),
        image("fill_image", "Immagine parte piena"),
    ];
    match kind {
        "cover" => list.push(num("radius", "Angoli", 0.0, 500.0, 1.0)),
        "text" => {
            list.push(Field {
                key: "text",
                label: "Testo",
                kind: FieldKind::Text,
            });
            list.extend(text);
        }
        "time" => {
            list.push(Field {
                key: "mode",
                label: "Mostra",
                kind: FieldKind::Choice(TIME),
            });
            list.extend(text);
        }
        "title" | "artist" | "album" | "title_artist" => list.extend(text),
        "progress" | "volume" => list.extend(bar),
        "button" => list.extend([
            Field {
                key: "action",
                label: "Azione",
                kind: FieldKind::Choice(ACTIONS),
            },
            Field {
                key: "icon",
                label: "Icona",
                kind: FieldKind::Choice(ICON_CHOICES),
            },
            num("icon_size", "Grandezza icona", 1.0, 200.0, 0.5),
            color("color", "Colore"),
            color("color_on", "Colore acceso"),
            image("image", "Immagine"),
            image("image_on", "Immagine accesa"),
            image("image_hover", "Col mouse sopra"),
            image("image_pressed", "Premuto"),
            color("background", "Sfondo"),
            color("background_hover", "Sfondo col mouse"),
            num("radius", "Angoli", 0.0, 500.0, 0.5),
        ]),
        "image" => list.extend([
            image("src", "Immagine"),
            num("radius", "Angoli", 0.0, 500.0, 0.5),
        ]),
        "rect" => list.extend([
            color("color", "Colore"),
            num("border", "Bordo", 0.0, 100.0, 0.5),
            color("border_color", "Colore bordo"),
            num("radius", "Angoli", 0.0, 500.0, 0.5),
        ]),
        "spectrum" => list.extend([
            num("bars", "Barrette", 2.0, 128.0, 1.0),
            color("color", "Colore"),
            num("gap", "Spazio", 0.0, 50.0, 0.5),
            num("radius", "Angoli", 0.0, 50.0, 0.5),
        ]),
        _ => {}
    }
    list.push(Field {
        key: "show",
        label: "Quando si vede",
        kind: FieldKind::Choice(SHOW),
    });
    list.push(num("opacity", "Opacità", 0.0, 1.0, 0.05));
    list
}

// Reading and writing values -------------------------------------------------------------------

fn pair(object: &Map<String, Value>, key: &str) -> Option<(f64, f64)> {
    let a = object.get(key)?.as_array()?;
    Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
}

fn round(v: f64) -> Value {
    let r = (v * 100.0).round() / 100.0;
    if r.fract() == 0.0 {
        json!(r as i64)
    } else {
        json!(r)
    }
}

/// A number of an object, with the editor's virtual keys: `x`, `y` (from "at"), `w`, `h` (from
/// "size" or "width"/"height").
pub fn number(object: &Map<String, Value>, key: &str) -> Option<f64> {
    match key {
        "x" => pair(object, "at").map(|p| p.0),
        "y" => pair(object, "at").map(|p| p.1),
        "w" => pair(object, "size")
            .map(|p| p.0)
            .or_else(|| object.get("width").and_then(Value::as_f64)),
        "h" => pair(object, "size")
            .map(|p| p.1)
            .or_else(|| object.get("height").and_then(Value::as_f64)),
        _ => object.get(key).and_then(Value::as_f64),
    }
}

pub fn set_number(object: &mut Map<String, Value>, key: &str, value: f64) {
    match key {
        "x" | "y" => {
            let (x, y) = pair(object, "at").unwrap_or((0.0, 0.0));
            let (x, y) = if key == "x" { (value, y) } else { (x, value) };
            object.insert("at".into(), json!([round(x), round(y)]));
        }
        "w" | "h" => {
            if let Some((w, h)) = pair(object, "size") {
                let (w, h) = if key == "w" { (value, h) } else { (w, value) };
                object.insert("size".into(), json!([round(w), round(h)]));
            } else {
                object.insert(
                    if key == "w" { "width" } else { "height" }.into(),
                    round(value),
                );
            }
        }
        _ => {
            object.insert(key.into(), round(value));
        }
    }
}

/// The skin's size as `w`/`h`.
pub fn skin_number(root: &Map<String, Value>, key: &str) -> Option<f64> {
    match key {
        "w" => pair(root, "size").map(|p| p.0),
        "h" => pair(root, "size").map(|p| p.1),
        _ => root.get(key).and_then(Value::as_f64),
    }
}

pub fn set_skin_number(root: &mut Map<String, Value>, key: &str, value: f64) {
    match key {
        "w" | "h" => {
            let old = pair(root, "size").unwrap_or((340.0, 120.0));
            let (w, h) = if key == "w" {
                (value, old.1)
            } else {
                (old.0, value)
            };
            root.insert("size".into(), json!([round(w), round(h)]));
            // A polygon follows the size: its points must stay inside.
            if let Some(points) = root
                .get_mut("shape")
                .and_then(|s| s.get_mut("polygon"))
                .and_then(Value::as_array_mut)
            {
                for point in points.iter_mut().filter_map(Value::as_array_mut) {
                    for (c, (new, old)) in point.iter_mut().zip([(w, old.0), (h, old.1)]) {
                        if let Some(v) = c.as_f64().filter(|_| old > 0.0) {
                            *c = round((v * new / old).min(new));
                        }
                    }
                }
            }
        }
        _ => {
            root.insert(key.into(), round(value));
        }
    }
}

/// The skin's background color: either "background": "#…" or "background": { "color" }.
pub fn background_color(root: &Map<String, Value>) -> Option<String> {
    match root.get("background")? {
        Value::String(s) => Some(s.clone()),
        Value::Object(o) => o.get("color").and_then(Value::as_str).map(str::to_owned),
        _ => None,
    }
}

pub fn background_image(root: &Map<String, Value>) -> Option<String> {
    root.get("background")?
        .as_object()?
        .get("image")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Sets the background's color or picture, keeping the other.
pub fn set_background(root: &mut Map<String, Value>, color: Option<String>, image: Option<String>) {
    match (color, image) {
        (None, None) => {
            root.remove("background");
        }
        (Some(c), None) => {
            root.insert("background".into(), json!(c));
        }
        (c, Some(i)) => {
            let mut o = Map::new();
            if let Some(c) = c {
                o.insert("color".into(), json!(c));
            }
            o.insert("image".into(), json!(i));
            root.insert("background".into(), Value::Object(o));
        }
    }
}

/// A new element of `kind`, ready to show, at (x, y).
pub fn new_element(kind: &str, x: f64, y: f64) -> Value {
    let at = json!([round(x), round(y)]);
    match kind {
        "cover" => json!({ "type": "cover", "at": at, "size": [80, 80], "radius": 8 }),
        "title" => {
            json!({ "type": "title", "at": at, "width": 180, "font_size": 14, "weight": "semibold", "scroll": true })
        }
        "artist" => {
            json!({ "type": "artist", "at": at, "width": 180, "font_size": 12, "color": "#97979a" })
        }
        "album" => {
            json!({ "type": "album", "at": at, "width": 180, "font_size": 12, "color": "#97979a" })
        }
        "title_artist" => {
            json!({ "type": "title_artist", "at": at, "width": 220, "font_size": 13, "scroll": true })
        }
        "text" => {
            json!({ "type": "text", "at": at, "width": 120, "text": "Testo", "font_size": 12 })
        }
        "time" => {
            json!({ "type": "time", "at": at, "width": 44, "mode": "elapsed", "font_size": 11, "color": "#97979a" })
        }
        "progress" => {
            json!({ "type": "progress", "at": at, "width": 180, "thickness": 4, "knob_size": 10 })
        }
        "volume" => {
            json!({ "type": "volume", "at": at, "width": 80, "thickness": 4, "knob_size": 10 })
        }
        "button" => {
            json!({ "type": "button", "at": at, "size": [28, 28], "action": "play_pause", "icon": "play", "icon_size": 14, "background": "#f0613d", "radius": 14, "color": "#111111" })
        }
        "image" => json!({ "type": "image", "at": at, "size": [60, 60] }),
        "rect" => {
            json!({ "type": "rect", "at": at, "size": [100, 40], "color": "#ffffff14", "radius": 8 })
        }
        _ => {
            json!({ "type": "spectrum", "at": at, "size": [80, 20], "bars": 16, "color": "#f0613d" })
        }
    }
}

/// A new skin: the example's look, under another name.
pub fn new_skin(name: &str) -> Value {
    let mut root: Value =
        serde_json::from_slice(crate::skin::EXAMPLE[0].1).unwrap_or_else(|_| json!({}));
    if let Some(o) = root.as_object_mut() {
        o.insert("name".into(), json!(name));
        o.insert("author".into(), json!(""));
        o.insert("version".into(), json!("1.0"));
    }
    root
}

/// Where new skins are made: Documents\LumiFi Skin\<name>, not yet taken.
pub fn new_skin_folder(name: &str) -> PathBuf {
    let base = dirs::document_dir()
        .unwrap_or_else(crate::settings::Paths::data_dir)
        .join("LumiFi Skin");
    let stem = crate::skin::folder_name(name);
    let mut n = 1;
    loop {
        let candidate = if n == 1 {
            base.join(&stem)
        } else {
            base.join(format!("{stem}-{n}"))
        };
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

/// Copies the example skin into a fresh folder named `name` and returns it.
pub fn create_skin(name: &str) -> std::io::Result<PathBuf> {
    let folder = new_skin_folder(name);
    std::fs::create_dir_all(&folder)?;
    for (file, bytes) in crate::skin::EXAMPLE {
        if *file != "skin.json" {
            std::fs::write(folder.join(file), bytes)?;
        }
    }
    write(&folder, &new_skin(name))?;
    Ok(folder)
}

pub fn write(folder: &Path, doc: &Value) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(doc).unwrap_or_default();
    std::fs::write(folder.join("skin.json"), text + "\n")
}

/// Copies a picture or font into the skin's folder (renamed if the name is taken by another
/// file) and returns the name to use in skin.json.
pub fn import_file(folder: &Path, source: &Path) -> std::io::Result<String> {
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let mut target = folder.join(&name);
    if target.exists() && std::fs::read(&target)? != std::fs::read(source)? {
        let stem = Path::new(&name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = Path::new(&name)
            .extension()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut n = 2;
        loop {
            target = folder.join(format!("{stem}-{n}.{ext}"));
            if !target.exists() {
                break;
            }
            n += 1;
        }
    }
    if !target.exists() {
        std::fs::copy(source, &target)?;
    }
    Ok(target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(name))
}

// Boxes and snapping ----------------------------------------------------------------------------

/// Where an element sits, in points: x, y, width, height.
pub fn element_box(e: &Element) -> (f32, f32, f32, f32) {
    let width = e.width.unwrap_or(match &e.kind {
        // As the mini player does.
        Kind::Text { .. } | Kind::Progress(_) | Kind::Volume(_) => 100.0,
        _ => 40.0,
    });
    let height = e.height.unwrap_or(match &e.kind {
        Kind::Text { style, .. } => style.size * 1.35,
        Kind::Progress(bar) | Kind::Volume(bar) => {
            bar.thickness
                .max(bar.knob.as_ref().map(|k| k.size).unwrap_or(0.0))
                + 6.0
        }
        _ => 20.0,
    });
    (e.x, e.y, width, height)
}

/// Snapping a moved box to the skin's edges and centre and to the other elements' edges and
/// centres: the corrected position, and the guide lines to draw (x and y in points).
pub fn snap(
    moving: (f32, f32, f32, f32),
    others: &[(f32, f32, f32, f32)],
    size: (f32, f32),
    reach: f32,
) -> ((f32, f32), Vec<f32>, Vec<f32>) {
    let (x, y, w, h) = moving;
    let mut xs = vec![0.0, size.0 / 2.0, size.0];
    let mut ys = vec![0.0, size.1 / 2.0, size.1];
    for &(ox, oy, ow, oh) in others {
        xs.extend([ox, ox + ow / 2.0, ox + ow]);
        ys.extend([oy, oy + oh / 2.0, oy + oh]);
    }
    let best = |at: f32, len: f32, lines: &[f32]| -> Option<(f32, f32)> {
        // Each of the moving box's left/centre/right against each line.
        [0.0, len / 2.0, len]
            .iter()
            .flat_map(|off| lines.iter().map(move |l| (l - (at + off), *l)))
            .filter(|(d, _)| d.abs() <= reach)
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
    };
    let (mut nx, mut ny) = (x, y);
    let mut gx = Vec::new();
    let mut gy = Vec::new();
    if let Some((d, line)) = best(x, w, &xs) {
        nx += d;
        gx.push(line);
    }
    if let Some((d, line)) = best(y, h, &ys) {
        ny += d;
        gy.push(line);
    }
    ((nx.round(), ny.round()), gx, gy)
}

// The preview picture ---------------------------------------------------------------------------

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn hex(c: gpui::Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (c.r * 255.0).round() as u8,
        (c.g * 255.0).round() as u8,
        (c.b * 255.0).round() as u8
    )
}

fn data_uri(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let mime = match ext.as_str() {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    };
    Some(format!("data:{mime};base64,{}", base64(&bytes)))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// What the preview shows in place of the music: the track playing, or a made-up one.
pub struct Sample {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<Vec<u8>>,
}

/// The skin drawn as an SVG picture, `scale` times its size: for `preview.png`.
pub fn preview_svg(
    skin: &Skin,
    sample: &Sample,
    scale: f32,
    icon: &dyn Fn(&str) -> Option<String>,
) -> String {
    let (w, h) = (skin.width, skin.height);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {w} {h}">"#,
        (w * scale).round(),
        (h * scale).round()
    );
    svg += &format!(
        r#"<clipPath id="all"><rect width="{w}" height="{h}" rx="{}"/></clipPath><g clip-path="url(#all)">"#,
        skin.corner_radius
    );
    let background = skin.background.unwrap_or(gpui::rgb(0x1f1f22));
    svg += &format!(
        r#"<rect width="{w}" height="{h}" fill="{}" fill-opacity="{}"/>"#,
        hex(background),
        background.a
    );
    if let Some(uri) = skin.background_image.as_deref().and_then(data_uri) {
        svg += &format!(
            r#"<image href="{uri}" width="{w}" height="{h}" preserveAspectRatio="none"/>"#
        );
    }
    let family = skin
        .font
        .clone()
        .unwrap_or_else(|| "Segoe UI, SF Pro Text, Inter, sans-serif".into());
    for (i, e) in skin.elements.iter().enumerate() {
        if matches!(e.show, crate::skin::Show::Hover | crate::skin::Show::Paused) {
            continue;
        }
        let (x, y, bw, bh) = element_box(e);
        let opacity = e.opacity;
        svg += &format!(r#"<g opacity="{opacity}">"#);
        match &e.kind {
            Kind::Cover { radius } => {
                svg += &format!(
                    r#"<clipPath id="c{i}"><rect x="{x}" y="{y}" width="{bw}" height="{bh}" rx="{radius}"/></clipPath>"#
                );
                match &sample.cover {
                    Some(bytes) => {
                        svg += &format!(
                            r#"<image clip-path="url(#c{i})" href="data:image/{};base64,{}" x="{x}" y="{y}" width="{bw}" height="{bh}" preserveAspectRatio="xMidYMid slice"/>"#,
                            if bytes.starts_with(b"\x89PNG") {
                                "png"
                            } else {
                                "jpeg"
                            },
                            base64(bytes)
                        );
                    }
                    None => {
                        svg += &format!(
                            r##"<rect x="{x}" y="{y}" width="{bw}" height="{bh}" rx="{radius}" fill="#f0613d"/>"##
                        );
                    }
                }
            }
            Kind::Text { source, style } => {
                use crate::skin::{Align, TextSource, TimeMode};
                let text = match source {
                    TextSource::Title => sample.title.clone(),
                    TextSource::Artist => sample.artist.clone(),
                    TextSource::Album => sample.album.clone(),
                    TextSource::TitleArtist => format!("{} · {}", sample.title, sample.artist),
                    TextSource::Fixed(t) => t.clone(),
                    TextSource::Time(TimeMode::Elapsed) => "1:42".into(),
                    TextSource::Time(TimeMode::Remaining) => "−2:27".into(),
                    TextSource::Time(TimeMode::Total) => "4:09".into(),
                    TextSource::Time(TimeMode::Both) => "1:42 / 4:09".into(),
                };
                let text = if style.uppercase {
                    text.to_uppercase()
                } else {
                    text
                };
                let (anchor, tx) = match style.align {
                    Align::Left => ("start", x),
                    Align::Center => ("middle", x + bw / 2.0),
                    Align::Right => ("end", x + bw),
                };
                let font = style.font.clone().unwrap_or_else(|| family.clone());
                svg += &format!(
                    r#"<clipPath id="t{i}"><rect x="{x}" y="{y}" width="{bw}" height="{bh}"/></clipPath>"#
                );
                svg += &format!(
                    r#"<text clip-path="url(#t{i})" x="{tx}" y="{}" font-family="{}" font-size="{}" font-weight="{}" fill="{}" fill-opacity="{}" text-anchor="{anchor}">{}</text>"#,
                    y + style.size * 1.05,
                    escape(&font),
                    style.size,
                    style.weight,
                    hex(style.color),
                    style.color.a,
                    escape(&text)
                );
            }
            Kind::Progress(bar) | Kind::Volume(bar) => {
                let fraction = if matches!(e.kind, Kind::Progress(_)) {
                    0.4
                } else {
                    0.7
                };
                let cy = y + bh / 2.0;
                let top = cy - bar.thickness / 2.0;
                svg += &format!(
                    r#"<rect x="{x}" y="{top}" width="{bw}" height="{}" rx="{}" fill="{}" fill-opacity="{}"/>"#,
                    bar.thickness,
                    bar.radius,
                    hex(bar.track),
                    bar.track.a
                );
                svg += &format!(
                    r#"<rect x="{x}" y="{top}" width="{}" height="{}" rx="{}" fill="{}" fill-opacity="{}"/>"#,
                    bw * fraction,
                    bar.thickness,
                    bar.radius,
                    hex(bar.fill),
                    bar.fill.a
                );
                if let Some(k) = &bar.knob {
                    svg += &format!(
                        r#"<circle cx="{}" cy="{cy}" r="{}" fill="{}"/>"#,
                        x + bw * fraction,
                        k.size / 2.0,
                        hex(k.color)
                    );
                }
            }
            Kind::Button(b) => {
                if let Some(bg) = b.background {
                    svg += &format!(
                        r#"<rect x="{x}" y="{y}" width="{bw}" height="{bh}" rx="{}" fill="{}" fill-opacity="{}"/>"#,
                        b.radius,
                        hex(bg),
                        bg.a
                    );
                }
                if let Some(uri) = b.image.as_deref().and_then(data_uri) {
                    svg += &format!(
                        r#"<image href="{uri}" x="{x}" y="{y}" width="{bw}" height="{bh}"/>"#
                    );
                }
                if let Some(svg_icon) = b.icon.as_deref().and_then(icon) {
                    let colored = svg_icon
                        .replace("currentColor", &hex(b.color))
                        .replace("#000000", &hex(b.color))
                        .replace("#000", &hex(b.color));
                    let s = b.icon_size;
                    svg += &format!(
                        r#"<image href="data:image/svg+xml;base64,{}" x="{}" y="{}" width="{s}" height="{s}"/>"#,
                        base64(colored.as_bytes()),
                        x + (bw - s) / 2.0,
                        y + (bh - s) / 2.0
                    );
                }
            }
            Kind::Image { src, radius } => {
                if let Some(uri) = data_uri(src) {
                    svg += &format!(
                        r#"<clipPath id="i{i}"><rect x="{x}" y="{y}" width="{bw}" height="{bh}" rx="{radius}"/></clipPath>"#
                    );
                    svg += &format!(
                        r#"<image clip-path="url(#i{i})" href="{uri}" x="{x}" y="{y}" width="{bw}" height="{bh}" preserveAspectRatio="none"/>"#
                    );
                }
            }
            Kind::Rect {
                color,
                border,
                border_color,
                radius,
            } => {
                svg += &format!(
                    r#"<rect x="{x}" y="{y}" width="{bw}" height="{bh}" rx="{radius}" fill="{}" fill-opacity="{}" stroke="{}" stroke-opacity="{}" stroke-width="{border}"/>"#,
                    hex(*color),
                    color.a,
                    hex(*border_color),
                    if *border > 0.0 { border_color.a } else { 0.0 }
                );
            }
            Kind::Spectrum {
                bars,
                color,
                gap,
                radius,
            } => {
                let n = *bars as f32;
                let bar_w = ((bw - gap * (n - 1.0)) / n).max(0.5);
                for b in 0..*bars {
                    let level = 0.25
                        + 0.7
                            * ((b as f32 * 1.7).sin().abs() * 0.8 + 0.2)
                            * (1.0 - b as f32 / n * 0.6);
                    let bar_h = (bh * level).max(1.0);
                    svg += &format!(
                        r#"<rect x="{}" y="{}" width="{bar_w}" height="{bar_h}" rx="{radius}" fill="{}" fill-opacity="{}"/>"#,
                        x + b as f32 * (bar_w + gap),
                        y + bh - bar_h,
                        hex(*color),
                        color.a
                    );
                }
            }
        }
        svg += "</g>";
    }
    svg += "</g></svg>";
    svg
}

/// Draws `svg` into a PNG file.
pub fn render_png(svg: &str, fonts: &[PathBuf], target: &Path) -> Result<(), String> {
    use resvg::{tiny_skia, usvg};
    let mut options = usvg::Options::default();
    {
        let db = options.fontdb_mut();
        db.load_system_fonts();
        for f in fonts {
            let _ = db.load_font_file(f);
        }
    }
    let tree = usvg::Tree::from_str(svg, &options).map_err(|e| e.to_string())?;
    let size = tree.size().to_int_size();
    let mut pixmap =
        tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("misura non valida")?;
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    pixmap.save_png(target).map_err(|e| e.to_string())
}

/// Zips the skin's folder into a `.lumiskin` file.
pub fn export(folder: &Path, target: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let mut files = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_none_or(|e| e != "lumiskin")
                && path.file_name().is_none_or(|n| n != BACKUP)
            {
                // Not the skins exported into the folder itself, this one included.
                files.push(path);
            }
        }
    }
    let file = std::fs::File::create(target)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for path in files {
        let relative = path.strip_prefix(folder).unwrap_or(&path);
        let name = relative.to_string_lossy().replace('\\', "/");
        zip.start_file(name, options)
            .map_err(std::io::Error::other)?;
        zip.write_all(&std::fs::read(&path)?)?;
    }
    zip.finish().map_err(std::io::Error::other)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_and_sizes_round_trip() {
        let mut e = new_element("title", 10.0, 20.0);
        let o = e.as_object_mut().unwrap();
        assert_eq!(number(o, "x"), Some(10.0));
        set_number(o, "w", 150.5);
        assert_eq!(o["width"], json!(150.5));
        let mut b = new_element("button", 0.0, 0.0);
        let o = b.as_object_mut().unwrap();
        set_number(o, "h", 30.0);
        assert_eq!(o["size"], json!([28, 30]));
    }

    #[test]
    fn snapping_finds_the_nearest_line() {
        let ((x, y), gx, gy) = snap(
            (48.0, 10.0, 20.0, 20.0),
            &[(70.0, 0.0, 10.0, 10.0)],
            (200.0, 100.0),
            3.0,
        );
        assert_eq!((x, y), (50.0, 10.0));
        assert_eq!(gx, vec![70.0]);
        assert_eq!(gy, vec![10.0]);
    }

    #[test]
    fn every_new_element_and_a_new_skin_are_valid() {
        let dir = std::env::temp_dir().join(format!("lumifi-doc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, bytes) in crate::skin::EXAMPLE {
            std::fs::write(dir.join(file), bytes).unwrap();
        }
        let mut doc = new_skin("Prova");
        let list = doc["elements"].as_array_mut().unwrap();
        for (kind, _) in TYPES {
            if *kind != "image" {
                list.push(new_element(kind, 5.0, 5.0));
            }
        }
        let skin = crate::skin::parse(&doc.to_string(), &dir).unwrap();
        assert_eq!(skin.name, "Prova");
        let svg = preview_svg(
            &skin,
            &Sample {
                title: "Titolo".into(),
                artist: "Artista".into(),
                album: "Album".into(),
                cover: None,
            },
            2.0,
            &|_| None,
        );
        let png = dir.join("preview.png");
        render_png(&svg, &[], &png).unwrap();
        assert!(png.metadata().unwrap().len() > 100);
        let out = std::env::temp_dir().join(format!("lumifi-doc-{}.lumiskin", std::process::id()));
        std::fs::remove_file(&png).unwrap();
        export(&dir, &out).unwrap();
        let installed = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        assert!(installed.file_names().any(|n| n == "skin.json"));
        std::fs::remove_file(&out).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_polygon_follows_the_size() {
        let mut skin = new_skin("Forma");
        let root = skin.as_object_mut().unwrap();
        root.insert("size".into(), json!([200, 100]));
        root.insert(
            "shape".into(),
            json!({ "polygon": [[0, 0], [200, 0], [100, 100]] }),
        );
        set_skin_number(root, "w", 100.0);
        assert_eq!(
            root["shape"]["polygon"],
            json!([[0, 0], [100, 0], [50, 100]])
        );
    }

    #[test]
    fn a_broken_element_keeps_its_place() {
        let mut skin = new_skin("Rotta");
        let count = skin["elements"].as_array().unwrap().len();
        let dir = std::env::temp_dir().join(format!("lumifi-broken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (file, bytes) in crate::skin::EXAMPLE {
            std::fs::write(dir.join(file), bytes).unwrap();
        }
        skin["elements"].as_array_mut().unwrap().insert(
            1,
            json!({ "type": "image", "at": [7, 8], "size": [20, 20] }),
        );
        assert!(crate::skin::parse(&skin.to_string(), &dir).is_err());
        let read = crate::skin::parse(&mark_broken(&skin, &dir).to_string(), &dir).unwrap();
        assert_eq!(read.elements.len(), count + 1);
        assert_eq!((read.elements[1].x, read.elements[1].y), (7.0, 8.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn base64_matches() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }
}
