//! Skins for the mini player: a `.lumiskin` file is a zip holding `skin.json` (the size of the
//! player and where each piece goes), its images (PNG or SVG), optional fonts and a
//! `preview.png`. Only a description: no scripts, so a skin from the internet cannot do harm.
//!
//! LumiFi's own strip and square are not skins and always work; a skin, when chosen, takes
//! their place, and LumiFi falls back to them if it cannot be read. The format is described for
//! skin makers in docs/SKINS.md.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use gpui::Rgba;
use serde_json::Value;

use crate::settings::Paths;

/// The format this LumiFi reads. Newer formats only add things.
pub const FORMAT: u64 = 1;

/// What a skin may weigh: a zip past these is refused before it is unpacked.
const MAX_FILES: usize = 200;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 50 * 1024 * 1024;
const MAX_ELEMENTS: usize = 200;
/// Sizes in points, at 100%.
const MIN_SIDE: f32 = 40.0;
const MAX_SIDE: f32 = 1600.0;

/// A skin read and checked: everything the mini player needs to draw it.
#[derive(Clone, Debug)]
pub struct Skin {
    pub name: String,
    pub author: String,
    pub version: String,
    /// The folder its files are in.
    pub folder: PathBuf,
    pub width: f32,
    pub height: f32,
    pub corner_radius: f32,
    /// The window's outline when it is not a rectangle.
    pub shape: Shape,
    pub background: Option<Rgba>,
    pub background_image: Option<PathBuf>,
    /// The font for text without its own, a family name.
    pub font: Option<String>,
    /// Font files to load before drawing.
    pub font_files: Vec<PathBuf>,
    pub elements: Vec<Element>,
}

/// The outline of a skin's window: outside it the desktop shows and clicks go through.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Shape {
    /// A rectangle (with `corner_radius`).
    #[default]
    Rect,
    /// An ellipse touching the four sides (a circle when the skin is square).
    Ellipse,
    /// A polygon, its corners in skin points.
    Polygon(Vec<(f32, f32)>),
    /// A picture as big as the skin: where it is see-through, so is the window.
    Mask(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Element {
    pub x: f32,
    pub y: f32,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub show: Show,
    pub opacity: f32,
    pub kind: Kind,
}

/// When an element is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Always,
    /// Only with the mouse over the player.
    Hover,
    /// Only without the mouse over it.
    Rest,
    Playing,
    Paused,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Cover {
        radius: f32,
    },
    Text {
        source: TextSource,
        style: TextStyle,
    },
    Progress(Bar),
    Volume(Bar),
    Button(Button),
    Image {
        src: PathBuf,
        radius: f32,
    },
    Rect {
        color: Rgba,
        border: f32,
        border_color: Rgba,
        radius: f32,
    },
    Spectrum {
        bars: usize,
        color: Rgba,
        gap: f32,
        radius: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TextSource {
    Title,
    Artist,
    Album,
    /// "Title · Artist", as on the strip.
    TitleArtist,
    Fixed(String),
    Time(TimeMode),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeMode {
    Elapsed,
    Remaining,
    Total,
    /// "1:42 / 4:09"
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct TextStyle {
    pub size: f32,
    pub color: Rgba,
    pub weight: u16,
    pub align: Align,
    pub font: Option<String>,
    /// Glides when too long, as the strip's title does.
    pub scroll: bool,
    pub uppercase: bool,
}

#[derive(Clone, Debug)]
pub struct Bar {
    pub track: Rgba,
    pub fill: Rgba,
    pub thickness: f32,
    pub radius: f32,
    pub knob: Option<Knob>,
    pub track_image: Option<PathBuf>,
    pub fill_image: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Knob {
    pub size: f32,
    pub color: Rgba,
    pub image: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Button {
    pub action: Action,
    /// One of LumiFi's own icons, drawn in `color` (or `color_on` when the button is on).
    pub icon: Option<String>,
    pub icon_size: f32,
    pub color: Rgba,
    pub color_on: Rgba,
    pub image: Option<PathBuf>,
    pub image_hover: Option<PathBuf>,
    pub image_pressed: Option<PathBuf>,
    /// For play/pause while playing; for shuffle, repeat and mute while on.
    pub image_on: Option<PathBuf>,
    pub background: Option<Rgba>,
    pub background_hover: Option<Rgba>,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    PlayPause,
    Previous,
    Next,
    Shuffle,
    Repeat,
    Mute,
    Library,
    Settings,
    Equalizer,
    Menu,
    Pin,
    Quit,
}

const ACTIONS: &[(&str, Action)] = &[
    ("play_pause", Action::PlayPause),
    ("previous", Action::Previous),
    ("next", Action::Next),
    ("shuffle", Action::Shuffle),
    ("repeat", Action::Repeat),
    ("mute", Action::Mute),
    ("library", Action::Library),
    ("settings", Action::Settings),
    ("equalizer", Action::Equalizer),
    ("menu", Action::Menu),
    ("pin", Action::Pin),
    ("quit", Action::Quit),
];

/// LumiFi's icons a skin may use by name.
pub const ICONS: &[&str] = &[
    "play",
    "pause",
    "previous",
    "next",
    "shuffle",
    "repeat",
    "repeat-one",
    "volume",
    "volume-off",
    "expand",
    "settings",
    "eq",
    "queue",
    "pin",
    "close",
    "heart",
    "heart-filled",
    "waves",
    "more",
];

// Reading -------------------------------------------------------------------------------------

/// A problem with a skin, said so its maker can fix it.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinError(pub String);

impl std::fmt::Display for SkinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(message: impl Into<String>) -> Result<T, SkinError> {
    Err(SkinError(message.into()))
}

/// Reads and checks the skin in `folder` (the one holding `skin.json`).
pub fn load(folder: &Path) -> Result<Skin, SkinError> {
    let path = folder.join("skin.json");
    let text = std::fs::read_to_string(&path)
        .or_else(|_| err("Manca il file skin.json nella cartella della skin."))?;
    parse(&text, folder)
}

/// Reads `skin.json`'s text; files are looked for in `folder`.
pub fn parse(text: &str, folder: &Path) -> Result<Skin, SkinError> {
    // "… non esiste, forse "color"?." reads badly: no full stop after a question.
    read_skin(text, folder).map_err(|e| SkinError(e.0.replace("?.", "?")))
}

fn read_skin(text: &str, folder: &Path) -> Result<Skin, SkinError> {
    let root: Value = serde_json::from_str(text).map_err(|e| {
        SkinError(format!(
            "skin.json, riga {} colonna {}: {}",
            e.line(),
            e.column(),
            json_problem(&e)
        ))
    })?;
    let root = root
        .as_object()
        .ok_or_else(|| SkinError("skin.json deve essere un oggetto { … }.".into()))?;
    let r = Reader {
        folder,
        at: "skin.json".into(),
    };
    r.known(
        root,
        &[
            "format",
            "name",
            "author",
            "version",
            "size",
            "corner_radius",
            "shape",
            "background",
            "font",
            "fonts",
            "elements",
        ],
    )?;
    let format = root.get("format").and_then(Value::as_u64).unwrap_or(0);
    if format == 0 {
        return err("skin.json: manca \"format\": 1.");
    }
    if format > FORMAT {
        return err(format!(
            "Questa skin è per una versione più nuova di LumiFi (formato {format}). Aggiorna LumiFi."
        ));
    }
    let name = r.string(root, "name")?.unwrap_or_default();
    if name.trim().is_empty() {
        return err("skin.json: manca il nome (\"name\").");
    }
    let (width, height) = r.pair(root, "size")?.ok_or_else(|| {
        SkinError("skin.json: manca la misura (\"size\": [larghezza, altezza]).".into())
    })?;
    if !(MIN_SIDE..=MAX_SIDE).contains(&width) || !(MIN_SIDE..=MAX_SIDE).contains(&height) {
        return err(format!(
            "skin.json: la misura deve stare tra {MIN_SIDE} e {MAX_SIDE} punti per lato."
        ));
    }
    let (background, background_image) = match root.get("background") {
        None => (None, None),
        Some(Value::String(_)) => (r.color(root, "background")?, None),
        Some(Value::Object(bg)) => {
            let r = r.inside("background");
            r.known(bg, &["color", "image"])?;
            (r.color(bg, "color")?, r.file(bg, "image")?)
        }
        Some(_) => {
            return err(
                "skin.json: \"background\" è un colore (\"#1f1f22\") o { \"color\", \"image\" }.",
            );
        }
    };
    let shape = match root.get("shape") {
        None => Shape::Rect,
        Some(Value::String(kind)) => match kind.as_str() {
            "rect" => Shape::Rect,
            "ellipse" => Shape::Ellipse,
            other => {
                return err(format!(
                    "skin.json: \"shape\": \"{other}\" non esiste (\"rect\", \"ellipse\", {{ \"polygon\": … }} o {{ \"mask\": \"forma.png\" }})."
                ));
            }
        },
        Some(Value::Object(shape)) => {
            let r = r.inside("shape");
            r.known(shape, &["polygon", "mask"])?;
            if let Some(mask) = r.file(shape, "mask")? {
                if !mask
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("png"))
                {
                    return err(
                        "skin.json › shape: \"mask\" deve essere un PNG con la trasparenza.",
                    );
                }
                Shape::Mask(mask)
            } else if let Some(points) = shape.get("polygon") {
                let list = points.as_array().ok_or_else(|| {
                    SkinError("skin.json › shape: \"polygon\" è una lista di punti, come [[0, 0], [100, 0], [50, 80]].".into())
                })?;
                let mut out = Vec::new();
                for point in list {
                    let pair = point
                        .as_array()
                        .filter(|a| a.len() == 2)
                        .and_then(|a| Some((a[0].as_f64()? as f32, a[1].as_f64()? as f32)));
                    match pair {
                        Some((x, y))
                            if (0.0..=width).contains(&x) && (0.0..=height).contains(&y) =>
                        {
                            out.push((x, y))
                        }
                        Some(_) => {
                            return err(
                                "skin.json › shape: i punti del poligono devono stare dentro la misura della skin.",
                            );
                        }
                        None => {
                            return err(
                                "skin.json › shape: ogni punto del poligono sono due numeri, come [12, 8].",
                            );
                        }
                    }
                }
                if !(3..=128).contains(&out.len()) {
                    return err("skin.json › shape: il poligono ha da 3 a 128 punti.");
                }
                Shape::Polygon(out)
            } else {
                return err(
                    "skin.json › shape: scrivi { \"polygon\": [[x, y], …] } o { \"mask\": \"forma.png\" }.",
                );
            }
        }
        Some(_) => {
            return err(
                "skin.json: \"shape\" è \"rect\", \"ellipse\", { \"polygon\": … } o { \"mask\": … }.",
            );
        }
    };
    let mut font_files = Vec::new();
    if let Some(fonts) = root.get("fonts") {
        let list = fonts.as_array().ok_or_else(|| {
            SkinError("skin.json: \"fonts\" è una lista di file, come [\"font.ttf\"].".into())
        })?;
        for f in list {
            let name = f
                .as_str()
                .ok_or_else(|| SkinError("skin.json: in \"fonts\" vanno nomi di file.".into()))?;
            let lower = name.to_ascii_lowercase();
            if !(lower.ends_with(".ttf") || lower.ends_with(".otf")) {
                return err(format!(
                    "skin.json: il font \"{name}\" deve essere .ttf o .otf."
                ));
            }
            font_files.push(r.existing(name)?);
        }
    }
    let list = root
        .get("elements")
        .and_then(Value::as_array)
        .ok_or_else(|| SkinError("skin.json: manca la lista \"elements\": [ … ].".into()))?;
    if list.len() > MAX_ELEMENTS {
        return err(format!("skin.json: al massimo {MAX_ELEMENTS} elementi."));
    }
    let elements = list
        .iter()
        .enumerate()
        .map(|(i, value)| element(i, value, folder))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Skin {
        name: name.trim().to_owned(),
        author: r.string(root, "author")?.unwrap_or_default(),
        version: r.string(root, "version")?.unwrap_or_default(),
        folder: folder.to_path_buf(),
        width,
        height,
        corner_radius: r
            .number(root, "corner_radius")?
            .unwrap_or(0.0)
            .clamp(0.0, 200.0),
        shape,
        background,
        background_image,
        font: r.string(root, "font")?,
        font_files,
        elements,
    })
}

fn json_problem(e: &serde_json::Error) -> String {
    use serde_json::error::Category;
    match e.classify() {
        Category::Eof => {
            crate::i18n::t("il file finisce prima del previsto (manca una } o una ]?)").into()
        }
        Category::Syntax => {
            let text = e.to_string();
            if text.contains("trailing comma") {
                "c'è una virgola di troppo prima di } o ]".into()
            } else if text.contains("expected `,` or `}`") || text.contains("expected `,` or `]`") {
                "manca una virgola".into()
            } else if text.contains("key must be a string") {
                "i nomi vanno tra virgolette doppie, come \"color\"".into()
            } else {
                crate::i18n::t("c'è un errore di scrittura del JSON").into()
            }
        }
        _ => e.to_string(),
    }
}

const COMMON: &[&str] = &["type", "at", "size", "width", "height", "show", "opacity"];

fn element(index: usize, value: &Value, folder: &Path) -> Result<Element, SkinError> {
    let object = value.as_object().ok_or_else(|| {
        SkinError(format!(
            "elements[{index}]: ogni elemento è un oggetto {{ \"type\": … }}."
        ))
    })?;
    let kind_name = object.get("type").and_then(Value::as_str).unwrap_or("");
    let r = Reader {
        folder,
        at: format!("elements[{index}] ({kind_name})"),
    };
    let own: &[&str] = match kind_name {
        "cover" => &["radius"],
        "title" | "artist" | "album" | "title_artist" | "text" | "time" => &[
            "text",
            "mode",
            "font_size",
            "color",
            "weight",
            "align",
            "font",
            "scroll",
            "uppercase",
        ],
        "progress" | "volume" => &[
            "track",
            "fill",
            "thickness",
            "radius",
            "knob",
            "knob_size",
            "knob_color",
            "knob_image",
            "track_image",
            "fill_image",
        ],
        "button" => &[
            "action",
            "icon",
            "icon_size",
            "color",
            "color_on",
            "image",
            "image_hover",
            "image_pressed",
            "image_on",
            "background",
            "background_hover",
            "radius",
        ],
        "image" => &["src", "radius"],
        "rect" => &["color", "border", "border_color", "radius"],
        "spectrum" => &["bars", "color", "gap", "radius"],
        "" => return err(format!("elements[{index}]: manca \"type\".")),
        other => {
            let types = [
                "cover",
                "title",
                "artist",
                "album",
                "title_artist",
                "text",
                "time",
                "progress",
                "volume",
                "button",
                "image",
                "rect",
                "spectrum",
            ];
            return err(format!(
                "elements[{index}]: il tipo \"{other}\" non esiste{}.",
                suggestion(other, &types)
            ));
        }
    };
    let allowed: Vec<&str> = COMMON.iter().chain(own).copied().collect();
    r.known(object, &allowed)?;
    let (x, y) = r
        .pair(object, "at")?
        .ok_or_else(|| SkinError(format!("{}: manca la posizione \"at\": [x, y].", r.at)))?;
    let (mut width, mut height) = (r.number(object, "width")?, r.number(object, "height")?);
    if let Some((w, h)) = r.pair(object, "size")? {
        width = Some(w);
        height = Some(h);
    }
    let show = match r.string(object, "show")?.as_deref() {
        None | Some("always") => Show::Always,
        Some("hover") => Show::Hover,
        Some("rest") => Show::Rest,
        Some("playing") => Show::Playing,
        Some("paused") => Show::Paused,
        Some(other) => {
            return err(format!(
                "{}: \"show\" può essere always, hover, rest, playing o paused, non \"{other}\".",
                r.at
            ));
        }
    };
    let need_size = |what: &str| -> Result<(), SkinError> {
        if width.is_none() || height.is_none() {
            return err(format!(
                "{}: {what} ha bisogno di \"size\": [larghezza, altezza].",
                r.at
            ));
        }
        Ok(())
    };
    let kind = match kind_name {
        "cover" => {
            need_size(crate::i18n::t("la copertina"))?;
            Kind::Cover {
                radius: r.number(object, "radius")?.unwrap_or(0.0),
            }
        }
        "title" | "artist" | "album" | "title_artist" | "text" | "time" => {
            if width.is_none() {
                return err(format!("{}: un testo ha bisogno di \"width\".", r.at));
            }
            let source = match kind_name {
                "title" => TextSource::Title,
                "artist" => TextSource::Artist,
                "album" => TextSource::Album,
                "title_artist" => TextSource::TitleArtist,
                "text" => TextSource::Fixed(
                    r.string(object, "text")?
                        .ok_or_else(|| SkinError(format!("{}: manca \"text\".", r.at)))?,
                ),
                _ => TextSource::Time(match r.string(object, "mode")?.as_deref() {
                    None | Some("elapsed") => TimeMode::Elapsed,
                    Some("remaining") => TimeMode::Remaining,
                    Some("total") => TimeMode::Total,
                    Some("both") => TimeMode::Both,
                    Some(other) => {
                        return err(format!(
                            "{}: \"mode\" può essere elapsed, remaining, total o both, non \"{other}\".",
                            r.at
                        ));
                    }
                }),
            };
            Kind::Text {
                source,
                style: TextStyle {
                    size: r
                        .number(object, "font_size")?
                        .unwrap_or(13.0)
                        .clamp(4.0, 200.0),
                    color: r.color(object, "color")?.unwrap_or(gpui::rgb(0xececea)),
                    weight: match r.string(object, "weight")?.as_deref() {
                        None | Some("regular") => 400,
                        Some("medium") => 500,
                        Some("semibold") => 600,
                        Some("bold") => 700,
                        Some(other) => {
                            return err(format!(
                                "{}: \"weight\" può essere regular, medium, semibold o bold, non \"{other}\".",
                                r.at
                            ));
                        }
                    },
                    align: match r.string(object, "align")?.as_deref() {
                        None | Some("left") => Align::Left,
                        Some("center") => Align::Center,
                        Some("right") => Align::Right,
                        Some(other) => {
                            return err(format!(
                                "{}: \"align\" può essere left, center o right, non \"{other}\".",
                                r.at
                            ));
                        }
                    },
                    font: r.string(object, "font")?,
                    scroll: r.boolean(object, "scroll")?.unwrap_or(false),
                    uppercase: r.boolean(object, "uppercase")?.unwrap_or(false),
                },
            }
        }
        "progress" | "volume" => {
            if width.is_none() {
                return err(format!("{}: una barra ha bisogno di \"width\".", r.at));
            }
            let knob_size = r.number(object, "knob_size")?;
            let knob_color = r.color(object, "knob_color")?;
            let knob_image = r.file(object, "knob_image")?;
            let knob = match r.boolean(object, "knob")? {
                Some(false) => None,
                Some(true) => Some(()),
                None => (knob_size.is_some() || knob_color.is_some() || knob_image.is_some())
                    .then_some(()),
            }
            .map(|()| Knob {
                size: knob_size.unwrap_or(12.0),
                color: knob_color.unwrap_or(gpui::rgb(0xffffff)),
                image: knob_image,
            });
            let bar = Bar {
                track: r.color(object, "track")?.unwrap_or(gpui::rgba(0xffffff26)),
                fill: r.color(object, "fill")?.unwrap_or(gpui::rgb(0xf0613d)),
                thickness: r
                    .number(object, "thickness")?
                    .unwrap_or(4.0)
                    .clamp(1.0, 100.0),
                radius: r.number(object, "radius")?.unwrap_or(2.0),
                knob,
                track_image: r.file(object, "track_image")?,
                fill_image: r.file(object, "fill_image")?,
            };
            if kind_name == "progress" {
                Kind::Progress(bar)
            } else {
                Kind::Volume(bar)
            }
        }
        "button" => {
            need_size(crate::i18n::t("un pulsante"))?;
            let name = r
                .string(object, "action")?
                .ok_or_else(|| SkinError(format!("{}: manca \"action\".", r.at)))?;
            let action = ACTIONS
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, a)| *a)
                .ok_or_else(|| {
                    let names: Vec<&str> = ACTIONS.iter().map(|(n, _)| *n).collect();
                    SkinError(format!(
                        "{}: l'azione \"{name}\" non esiste{}. Azioni: {}.",
                        r.at,
                        suggestion(&name, &names),
                        names.join(", ")
                    ))
                })?;
            let icon = r.string(object, "icon")?;
            if let Some(icon) = &icon
                && !ICONS.contains(&icon.as_str())
            {
                return err(format!(
                    "{}: l'icona \"{icon}\" non esiste{}. Icone: {}.",
                    r.at,
                    suggestion(icon, ICONS),
                    ICONS.join(", ")
                ));
            }
            let image = r.file(object, "image")?;
            if icon.is_none() && image.is_none() {
                return err(format!(
                    "{}: un pulsante ha bisogno di \"image\" o di \"icon\".",
                    r.at
                ));
            }
            Kind::Button(Button {
                action,
                icon,
                icon_size: r.number(object, "icon_size")?.unwrap_or(14.0),
                color: r.color(object, "color")?.unwrap_or(gpui::rgb(0xececea)),
                color_on: r.color(object, "color_on")?.unwrap_or(gpui::rgb(0xf0613d)),
                image,
                image_hover: r.file(object, "image_hover")?,
                image_pressed: r.file(object, "image_pressed")?,
                image_on: r.file(object, "image_on")?,
                background: r.color(object, "background")?,
                background_hover: r.color(object, "background_hover")?,
                radius: r.number(object, "radius")?.unwrap_or(0.0),
            })
        }
        "image" => {
            need_size("un'immagine")?;
            Kind::Image {
                src: r
                    .file(object, "src")?
                    .ok_or_else(|| SkinError(format!("{}: manca \"src\".", r.at)))?,
                radius: r.number(object, "radius")?.unwrap_or(0.0),
            }
        }
        "rect" => {
            need_size(crate::i18n::t("un rettangolo"))?;
            Kind::Rect {
                color: r.color(object, "color")?.unwrap_or(gpui::rgba(0x00000000)),
                border: r.number(object, "border")?.unwrap_or(0.0),
                border_color: r
                    .color(object, "border_color")?
                    .unwrap_or(gpui::rgba(0xffffff26)),
                radius: r.number(object, "radius")?.unwrap_or(0.0),
            }
        }
        _ => {
            need_size(crate::i18n::t("lo spettro"))?;
            Kind::Spectrum {
                bars: r.number(object, "bars")?.unwrap_or(24.0).clamp(2.0, 128.0) as usize,
                color: r.color(object, "color")?.unwrap_or(gpui::rgb(0xf0613d)),
                gap: r.number(object, "gap")?.unwrap_or(2.0).max(0.0),
                radius: r.number(object, "radius")?.unwrap_or(1.0),
            }
        }
    };
    Ok(Element {
        x,
        y,
        width,
        height,
        show,
        opacity: r.number(object, "opacity")?.unwrap_or(1.0).clamp(0.0, 1.0),
        kind,
    })
}

/// Reads values out of one object of skin.json, with messages that say where.
struct Reader<'a> {
    folder: &'a Path,
    at: String,
}

impl Reader<'_> {
    fn inside(&self, key: &str) -> Reader<'_> {
        Reader {
            folder: self.folder,
            at: format!("{} › {key}", self.at),
        }
    }

    /// Refuses names it does not know, with the closest one it does.
    fn known(
        &self,
        object: &serde_json::Map<String, Value>,
        allowed: &[&str],
    ) -> Result<(), SkinError> {
        for key in object.keys() {
            if !allowed.contains(&key.as_str()) {
                return err(format!(
                    "{}: \"{key}\" non esiste{}.",
                    self.at,
                    suggestion(key, allowed)
                ));
            }
        }
        Ok(())
    }

    fn number(
        &self,
        o: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<Option<f32>, SkinError> {
        match o.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_f64()
                .map(|n| Some(n as f32))
                .ok_or_else(|| SkinError(format!("{}: \"{key}\" deve essere un numero.", self.at))),
        }
    }

    fn boolean(
        &self,
        o: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<Option<bool>, SkinError> {
        match o.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_bool()
                .map(Some)
                .ok_or_else(|| SkinError(format!("{}: \"{key}\" è true o false.", self.at))),
        }
    }

    fn string(
        &self,
        o: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<Option<String>, SkinError> {
        match o.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_str()
                .map(|s| Some(s.to_owned()))
                .ok_or_else(|| SkinError(format!("{}: \"{key}\" va tra virgolette.", self.at))),
        }
    }

    fn pair(
        &self,
        o: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<Option<(f32, f32)>, SkinError> {
        match o.get(key) {
            None => Ok(None),
            Some(v) => match v
                .as_array()
                .map(|a| a.iter().map(Value::as_f64).collect::<Vec<_>>())
            {
                Some(a) if a.len() == 2 && a.iter().all(Option::is_some) => Ok(Some((
                    a[0].unwrap_or(0.0) as f32,
                    a[1].unwrap_or(0.0) as f32,
                ))),
                _ => err(format!(
                    "{}: \"{key}\" sono due numeri, come [12, 8].",
                    self.at
                )),
            },
        }
    }

    fn color(
        &self,
        o: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<Option<Rgba>, SkinError> {
        match self.string(o, key)? {
            None => Ok(None),
            Some(text) => parse_color(&text).map(Some).ok_or_else(|| {
                SkinError(format!(
                    "{}: \"{key}\": \"{text}\" non è un colore. Si scrive come \"#f0613d\" o \"#f0613d80\" (con trasparenza).",
                    self.at
                ))
            }),
        }
    }

    /// A file of the skin that must exist and be a picture LumiFi draws.
    fn file(
        &self,
        o: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Result<Option<PathBuf>, SkinError> {
        let Some(name) = self.string(o, key)? else {
            return Ok(None);
        };
        let lower = name.to_ascii_lowercase();
        if ![".png", ".svg", ".jpg", ".jpeg", ".webp", ".gif"]
            .iter()
            .any(|e| lower.ends_with(e))
        {
            return err(format!(
                "{}: \"{key}\": \"{name}\" deve essere PNG, SVG, JPG, WebP o GIF.",
                self.at
            ));
        }
        self.existing(&name).map(Some)
    }

    fn existing(&self, name: &str) -> Result<PathBuf, SkinError> {
        let relative = Path::new(name);
        if relative.is_absolute()
            || relative
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return err(format!(
                "{}: \"{name}\" deve stare dentro la cartella della skin.",
                self.at
            ));
        }
        let path = self.folder.join(relative);
        if !path.is_file() {
            return err(format!(
                "{}: il file \"{name}\" non c'è nella skin.",
                self.at
            ));
        }
        Ok(path)
    }
}

/// "#rgb", "#rrggbb" or "#rrggbbaa".
pub fn parse_color(text: &str) -> Option<Rgba> {
    let hex = text.trim().strip_prefix('#')?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        3 => {
            let (r, g, b) = ((value >> 8) & 0xf, (value >> 4) & 0xf, value & 0xf);
            Some(gpui::rgb(
                ((r * 0x11) << 16) | ((g * 0x11) << 8) | (b * 0x11),
            ))
        }
        6 => Some(gpui::rgb(value)),
        8 => Some(gpui::rgba(value)),
        _ => None,
    }
}

/// ", forse \"color\"?" when a known name is close to the wrong one.
fn suggestion(wrong: &str, known: &[&str]) -> String {
    let best = known
        .iter()
        .map(|k| (k, distance(wrong, k)))
        .min_by_key(|(_, d)| *d);
    match best {
        Some((k, d)) if d <= 2.max(wrong.len() / 3) => format!(", forse \"{k}\"?"),
        _ => String::new(),
    }
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ca != *cb));
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

// Installed skins -----------------------------------------------------------------------------

/// Where installed skins live, one folder each.
pub fn skins_dir() -> PathBuf {
    Paths::data_dir().join("skins")
}

/// The installed skins, by folder name, each read or with the reason it cannot be.
pub fn installed() -> BTreeMap<String, Result<Skin, SkinError>> {
    let mut found = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(skins_dir()) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        found.insert(name, load(&path));
    }
    found
}

/// Installs a `.lumiskin` file: checks it fully before it lands among the skins. Returns the
/// folder name it got.
pub fn install(file: &Path) -> Result<String, SkinError> {
    install_as(file, false)
}

/// Installs a skin from the editor: over the copy installed before (same name and author),
/// whatever its version says.
pub fn install_again(file: &Path) -> Result<String, SkinError> {
    install_as(file, true)
}

fn install_as(file: &Path, again: bool) -> Result<String, SkinError> {
    let reader = std::fs::File::open(file)
        .or_else(|_| err(crate::i18n::t("Non riesco ad aprire il file della skin.")))?;
    let mut archive = zip::ZipArchive::new(reader).or_else(|_| {
        err(crate::i18n::t(
            "Questo file non è una skin di LumiFi (un .lumiskin è uno zip).",
        ))
    })?;
    if archive.len() > MAX_FILES {
        return err(format!("La skin ha troppi file (al massimo {MAX_FILES})."));
    }
    let root = skins_dir();
    std::fs::create_dir_all(&root).or_else(|_| {
        err(crate::i18n::t(
            "Non riesco a creare la cartella delle skin.",
        ))
    })?;
    let staging = root.join(format!(".install-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)
        .or_else(|_| err(crate::i18n::t("Non riesco a preparare la skin.")))?;
    let result = (|| {
        let mut total = 0u64;
        // Skins made by zipping their folder have everything one level down: strip it.
        let prefix = common_prefix(&mut archive);
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .or_else(|_| err(crate::i18n::t("Il file della skin è rovinato.")))?;
            if entry.is_dir() {
                continue;
            }
            let Some(name) = entry.enclosed_name() else {
                return err(crate::i18n::t("La skin contiene un percorso non valido."));
            };
            let name = match &prefix {
                Some(p) => name.strip_prefix(p).map(Path::to_path_buf).unwrap_or(name),
                None => name,
            };
            if entry.size() > MAX_FILE_BYTES {
                return err(format!(
                    "\"{}\" è troppo grande (al massimo 8 MB per file).",
                    name.display()
                ));
            }
            total += entry.size();
            if total > MAX_TOTAL_BYTES {
                return err(crate::i18n::t(
                    "La skin è troppo grande (al massimo 50 MB).",
                ));
            }
            let target = staging.join(&name);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .or_else(|_| err(crate::i18n::t("Non riesco a scrivere la skin.")))?;
            }
            let mut bytes = Vec::with_capacity(entry.size() as usize);
            // At most what the header claims: a lying header cannot fill the disk.
            (&mut entry)
                .take(MAX_FILE_BYTES + 1)
                .read_to_end(&mut bytes)
                .or_else(|_| err(crate::i18n::t("Il file della skin è rovinato.")))?;
            if bytes.len() as u64 > MAX_FILE_BYTES {
                return err(crate::i18n::t("Un file della skin è troppo grande."));
            }
            std::fs::write(&target, bytes)
                .or_else(|_| err(crate::i18n::t("Non riesco a scrivere la skin.")))?;
        }
        let skin = load(&staging)?;
        let folder = free_folder(&root, &skin, &staging, again);
        std::fs::rename(&staging, root.join(&folder))
            .or_else(|_| err(crate::i18n::t("Non riesco a installare la skin.")))?;
        Ok(folder)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

/// Where a skin being installed goes. The very same skin again, or a new version of it (same
/// author, another version number), replaces the old one; any other skin whose name is already
/// taken (say an edited copy) gets its own folder, "name-2", "name-3"…, so both stay.
fn free_folder(root: &Path, skin: &Skin, staging: &Path, again: bool) -> String {
    let base = folder_name(&skin.name);
    let text = |p: &Path| std::fs::read(p.join("skin.json")).ok();
    let mut n = 1;
    loop {
        let folder = if n == 1 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        let target = root.join(&folder);
        if !target.exists() {
            return folder;
        }
        let identical = text(&target).is_some() && text(&target) == text(staging);
        let update = load(&target).is_ok_and(|old| {
            old.author == skin.author
                && (old.version != skin.version || (again && old.name == skin.name))
        });
        if (identical || update) && std::fs::remove_dir_all(&target).is_ok() {
            return folder;
        }
        n += 1;
    }
}

/// When every file of the zip sits in one folder, that folder.
fn common_prefix<R: Read + std::io::Seek>(archive: &mut zip::ZipArchive<R>) -> Option<PathBuf> {
    if archive.file_names().any(|n| n == "skin.json") {
        return None;
    }
    let first = archive
        .file_names()
        .find(|n| n.ends_with("/skin.json"))?
        .trim_end_matches("skin.json")
        .to_owned();
    archive
        .file_names()
        .all(|n| n.starts_with(&first))
        .then(|| PathBuf::from(first.trim_end_matches('/')))
}

/// A folder name from a skin's name: letters, digits and dashes.
pub fn folder_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() { "skin".into() } else { out }
}

pub fn remove(folder: &str) -> bool {
    !folder.is_empty()
        && !folder.contains(['/', '\\'])
        && std::fs::remove_dir_all(skins_dir().join(folder)).is_ok()
}

/// The newest change to any file of the skin in `folder`, for creator mode.
pub fn last_change(folder: &Path) -> Option<std::time::SystemTime> {
    let mut newest = None;
    let mut stack = vec![folder.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).ok()?.flatten() {
            seen += 1;
            if seen > 2 * MAX_FILES {
                return newest;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if let Ok(modified) = meta.modified() {
                newest = newest.max(Some(modified));
            }
        }
    }
    newest
}

// The example skin, shipped inside LumiFi -----------------------------------------------------

/// The example skin's files: a start for skin makers.
pub const EXAMPLE: &[(&str, &[u8])] = &[
    ("skin.json", include_bytes!("../skins/esempio/skin.json")),
    ("play.svg", include_bytes!("../skins/esempio/play.svg")),
    ("pause.svg", include_bytes!("../skins/esempio/pause.svg")),
    (
        "LEGGIMI.txt",
        include_bytes!("../skins/esempio/LEGGIMI.txt"),
    ),
];

/// Puts the example skin among the installed ones (replacing an older copy). Returns its folder.
/// The folder of the square mini player, a skin that comes with LumiFi.
pub const SQUARE: &str = "quadrato";

const SQUARE_FILES: &[(&str, &[u8])] =
    &[("skin.json", include_bytes!("../skins/quadrato/skin.json"))];

/// Puts the skins that come with LumiFi among the installed ones, if missing or older.
pub fn install_bundled() {
    let folder = skins_dir().join(SQUARE);
    let bundled = std::str::from_utf8(SQUARE_FILES[0].1)
        .ok()
        .and_then(|text| parse(text, &folder).ok());
    let current = load(&folder).ok();
    let fresh = match (&current, &bundled) {
        (Some(current), Some(bundled)) => {
            current.author == bundled.author && current.version != bundled.version
        }
        (None, _) => true,
        _ => false,
    };
    if !fresh {
        return;
    }
    if std::fs::create_dir_all(&folder).is_err() {
        return;
    }
    for (name, bytes) in SQUARE_FILES {
        if let Err(error) = std::fs::write(folder.join(name), bytes) {
            log::warn!("cannot write the square skin: {error}");
        }
    }
}

pub fn install_example() -> Result<String, SkinError> {
    let folder = skins_dir().join("esempio");
    std::fs::create_dir_all(&folder).or_else(|_| {
        err(crate::i18n::t(
            "Non riesco a creare la cartella delle skin.",
        ))
    })?;
    for (name, bytes) in EXAMPLE {
        std::fs::write(folder.join(name), bytes)
            .or_else(|_| err(crate::i18n::t("Non riesco a scrivere la skin d'esempio.")))?;
    }
    load(&folder)?;
    Ok("esempio".into())
}

// The skin in use ------------------------------------------------------------------------------

/// The skin the mini player shows, read once and shared. In creator mode it watches its folder
/// and reloads on every save, keeping the last good version on screen while there is an error.
pub struct ActiveSkin {
    pub skin: Option<std::rc::Rc<Skin>>,
    /// Why the chosen skin cannot be shown (the mini player is LumiFi's own meanwhile, except in
    /// creator mode, where the last good version stays).
    pub error: Option<gpui::SharedString>,
    /// Where it was read from, to notice when the choice changes.
    source: Option<PathBuf>,
    creator: bool,
    stamp: Option<std::time::SystemTime>,
    fonts: std::collections::HashSet<PathBuf>,
    _watch: Option<gpui::Task<()>>,
    _settings: Option<gpui::Subscription>,
}

struct GlobalSkin(gpui::Entity<ActiveSkin>);

impl gpui::Global for GlobalSkin {}

pub fn active(cx: &gpui::App) -> gpui::Entity<ActiveSkin> {
    cx.global::<GlobalSkin>().0.clone()
}

/// Reads the chosen skin at start and follows the settings from then on.
pub fn install_active(cx: &mut gpui::App) {
    use gpui::AppContext;
    let entity = cx.new(|cx| {
        let settings = crate::settings::settings(cx);
        let mut this = ActiveSkin {
            skin: None,
            error: None,
            source: None,
            creator: false,
            stamp: None,
            fonts: Default::default(),
            _watch: None,
            _settings: None,
        };
        this._settings = Some(cx.observe(&settings, |this: &mut ActiveSkin, _, cx| {
            this.follow_settings(cx)
        }));
        this.follow_settings(cx);
        this
    });
    cx.set_global(GlobalSkin(entity));
}

impl ActiveSkin {
    fn follow_settings(&mut self, cx: &mut gpui::Context<Self>) {
        let value = &crate::settings::settings(cx).read(cx).value;
        let (source, creator) = match (&value.skin_folder, value.skin.as_str()) {
            (Some(folder), _) => (Some(folder.clone()), true),
            (None, "") => (None, false),
            (None, name) => (Some(skins_dir().join(name)), false),
        };
        if source == self.source && creator == self.creator {
            return;
        }
        self.source = source;
        self.creator = creator;
        self.skin = None;
        self.error = None;
        self.stamp = None;
        self.reload(cx);
        self._watch = creator.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(600))
                        .await;
                    let Ok(()) = this.update(cx, |this, cx| this.check_folder(cx)) else {
                        break;
                    };
                }
            })
        });
    }

    /// Creator mode: reloads when a file in the folder changed.
    fn check_folder(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(folder) = &self.source else { return };
        let stamp = last_change(folder);
        if stamp != self.stamp {
            self.reload(cx);
        }
    }

    pub fn reload(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(folder) = self.source.clone() else {
            cx.notify();
            return;
        };
        self.stamp = last_change(&folder);
        match load(&folder) {
            Ok(skin) => {
                for file in &skin.font_files {
                    if self.fonts.insert(file.clone())
                        && let Ok(bytes) = std::fs::read(file)
                        && let Err(e) = cx.text_system().add_fonts(vec![bytes.into()])
                    {
                        log::warn!("skin font {}: {e}", file.display());
                    }
                }
                self.skin = Some(std::rc::Rc::new(skin));
                self.error = None;
            }
            Err(error) => {
                log::warn!("skin {}: {error}", folder.display());
                if !self.creator {
                    self.skin = None;
                }
                self.error = Some(error.0.into());
            }
        }
        cx.notify();
    }

    pub fn is_creator(&self) -> bool {
        self.creator
    }
}

/// Files dropped on a LumiFi window: `.lumiskin` ones are installed, and the last one is put
/// on. Returns true when there were skins (the drop was about them, not music).
pub fn take_dropped(paths: &[PathBuf], cx: &mut gpui::App) -> bool {
    let skins: Vec<&PathBuf> = paths
        .iter()
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lumiskin"))
        })
        .collect();
    if skins.is_empty() {
        return false;
    }
    let mut chosen = None;
    let mut problem = None;
    for path in skins {
        match install(path) {
            Ok(folder) => chosen = Some(folder),
            Err(e) => problem = Some(e.0),
        }
    }
    let settings = crate::settings::settings(cx);
    if let Some(folder) = chosen {
        settings.update(cx, |s, cx| {
            s.update(cx, |v| {
                v.skin = folder;
                v.skin_folder = None;
            })
        });
        crate::spotify::spotify(cx).update(cx, |s, cx| {
            s.notify_user(
                crate::i18n::t("Skin installata: la vedi nel mini player.").into(),
                cx,
            )
        });
        // Reloads even when the same skin was installed again (an update).
        active(cx).update(cx, |a, cx| a.reload(cx));
    }
    if let Some(problem) = problem {
        active(cx).update(cx, |a, cx| {
            a.error = Some(problem.into());
            cx.notify();
        });
    }
    true
}

#[cfg(test)]
mod bundled_tests {
    #[test]
    fn the_square_skin_reads() {
        let text = std::str::from_utf8(super::SQUARE_FILES[0].1).unwrap();
        let skin = super::parse(text, std::path::Path::new("."));
        assert!(skin.is_ok(), "{:?}", skin.err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lumifi-skin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_example_skin_reads() {
        let dir = temp("example");
        for (name, bytes) in EXAMPLE {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        let skin = load(&dir).unwrap();
        assert_eq!(skin.name, "Esempio");
        assert!(skin.elements.len() > 5);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mistakes_are_explained() {
        let dir = temp("errors");
        let bad = |json: &str| parse(json, &dir).unwrap_err().0;
        assert!(bad("{ \"format\": 1, ").contains("riga 1"));
        assert!(bad(r#"{"format":1,"name":"x","size":[100,50],"elements":[{"type":"titel","at":[0,0]}]}"#)
            .contains("forse \"title\""));
        assert!(bad(r##"{"format":1,"name":"x","size":[100,50],"elements":[{"type":"title","at":[0,0],"width":50,"colour":"#fff"}]}"##)
            .contains("forse \"color\""));
        assert!(bad(r#"{"format":1,"name":"x","size":[100,50],"elements":[{"type":"button","at":[0,0],"size":[10,10],"action":"play","icon":"play"}]}"#)
            .contains("non esiste"));
        assert!(bad(r#"{"format":1,"name":"x","size":[100,50],"elements":[{"type":"image","at":[0,0],"size":[10,10],"src":"missing.png"}]}"#)
            .contains("non c'è"));
        assert!(bad(r#"{"format":1,"name":"x","size":[100,50],"elements":[{"type":"image","at":[0,0],"size":[10,10],"src":"../x.png"}]}"#)
            .contains("dentro la cartella"));
        assert!(
            bad(r#"{"format":9,"name":"x","size":[100,50],"elements":[]}"#).contains("più nuova")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn colors_and_names() {
        assert_eq!(parse_color("#fff"), Some(gpui::rgb(0xffffff)));
        assert_eq!(parse_color("#f0613d80"), Some(gpui::rgba(0xf0613d80)));
        assert_eq!(parse_color("rosso"), None);
        assert_eq!(folder_name("La Mia Skin!"), "la-mia-skin");
    }

    #[test]
    fn installs_from_a_zip_with_a_folder_inside() {
        use std::io::Write;
        let dir = temp("install");
        let file = dir.join("prova.lumiskin");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, bytes) in EXAMPLE {
            zip.start_file(format!("esempio/{name}"), options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&file).unwrap()).unwrap();
        assert_eq!(common_prefix(&mut archive), Some(PathBuf::from("esempio")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
