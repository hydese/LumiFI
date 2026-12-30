//! The colour of the cover playing, behind the library (the "Copertina" design).
//!
//! It costs nothing per frame: once per cover, in the background, the cover is shrunk to a few
//! pixels, blurred, spread over a large picture and faded out towards the edges, and saved as a
//! PNG in the cache. The library then draws that picture like any other image.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use std::time::{Duration, Instant};

use gpui::{AnyElement, IntoElement, ObjectFit, Styled, StyledImage, Window, img};
use image::{Rgba, RgbaImage, imageops};

use crate::playback::Playback;

/// The picture's size; drawn larger, it stays soft.
const WIDTH: u32 = 360;
const HEIGHT: u32 = 240;

/// Cover id → the glow picture (`None` while it is being made or if it failed).
static GLOWS: LazyLock<Mutex<HashMap<u64, Option<PathBuf>>>> = LazyLock::new(Mutex::default);

fn folder() -> PathBuf {
    crate::settings::Paths::cache_dir().join("glow")
}

/// How long one song's colour takes to dissolve into the next.
const DISSOLVE: Duration = Duration::from_millis(500);

/// How strong the glow is drawn for the "Colore della copertina" setting (0 off, 1 tenue,
/// 2 normale, 3 forte), in the dark and light themes.
pub fn strength(level: u8, dark: bool) -> f32 {
    match (level, dark) {
        (0, _) => 0.0,
        (1, true) => 0.32,
        (1, false) => 0.18,
        (3, true) => 0.75,
        (3, false) => 0.45,
        (_, true) => 0.5,
        (_, false) => 0.3,
    }
}

/// How much of a player's edge colour the same setting leaves, on the bar and on the strip:
/// "normale" is the look chosen for the bar, the others a little less and a little more.
pub fn edge_level(level: u8) -> f32 {
    match level {
        0 => 0.0,
        1 => 0.5,
        3 => 1.25,
        _ => 1.0,
    }
}

/// The key a track's glow is kept under.
pub fn key_of(path: &std::path::Path) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault};
    BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().hash_one(path)
}

/// A colour chosen in the settings, dressed as a cover: a picture all of that colour, under a
/// path of its own.
fn one_colour(colour: gpui::Rgba) -> (PathBuf, std::sync::Arc<gpui::Image>) {
    type Cover = (PathBuf, std::sync::Arc<gpui::Image>);
    static LAST: Mutex<Option<Cover>> = Mutex::new(None);
    let path = PathBuf::from(format!("colour:{}", crate::themes::hex(colour)));
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((of, image)) = last.as_ref()
        && *of == path
    {
        return (path, image.clone());
    }
    let byte = |v: f32| (v * 255.0).round() as u8;
    let flat = image::RgbaImage::from_pixel(
        32,
        32,
        image::Rgba([byte(colour.r), byte(colour.g), byte(colour.b), 255]),
    );
    let mut bytes = std::io::Cursor::new(Vec::new());
    if let Err(error) = flat.write_to(&mut bytes, image::ImageFormat::Png) {
        log::warn!("glow of one colour: {error}");
    }
    let image = std::sync::Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        bytes.into_inner(),
    ));
    // The players take it as it was chosen, not made more vivid as a cover's.
    if let Ok(mut map) = COLOURS.lock() {
        map.get_or_insert_with(HashMap::new)
            .insert(key_of(&path), Some([colour.into(), colour.into()]));
    }
    *last = Some((path.clone(), image.clone()));
    (path, image)
}

/// The song playing and its cover (or the one colour chosen in the settings), for
/// [`Fade::layers`].
pub fn playing(
    playback: &gpui::Entity<Playback>,
    cx: &gpui::App,
) -> Option<(PathBuf, std::sync::Arc<gpui::Image>)> {
    let chosen = &crate::settings::settings(cx).read(cx).value.glow_colour;
    if let Some(colour) = crate::themes::parse_color(chosen) {
        return Some(one_colour(colour));
    }
    let now = playback.read(cx).shown_now()?;
    Some((now.path.clone(), now.cover.clone()?))
}

/// The glow of the song playing, dissolving from the previous song's over half a second.
#[derive(Default)]
pub struct Fade {
    current: Option<(u64, PathBuf)>,
    previous: Option<PathBuf>,
    since: Option<Instant>,
    /// The strength it was last drawn at, for fading out when switched off.
    shown: f32,
    /// Round corners for the layers, in pixels, when they sit in a rounded card: gpui clips
    /// children to a rectangle, not to the parent's corners.
    pub radius: f32,
    /// The pictures worked out at the window's size, for the current and previous songs.
    sharp: Vec<Sharp>,
    /// The solid colour under the layers. Known, the pictures are worked out already laid
    /// over it (opaque: the screen only copies them, with no second rounding that brings the
    /// steps back).
    pub under: Option<gpui::Rgba>,
}

/// A glow picture at the window's own size, being made or made.
struct Sharp {
    path: PathBuf,
    size: (u32, u32),
    /// The colour under it and the strength it was laid at (see `Fade::under`).
    bake: Option<([u8; 3], u16)>,
    picture: std::sync::Arc<Mutex<Option<std::sync::Arc<gpui::RenderImage>>>>,
}

impl Fade {
    /// The layers to put behind everything (at most two, only while dissolving).
    pub fn layers(
        &mut self,
        now: Option<(PathBuf, std::sync::Arc<gpui::Image>)>,
        strength: f32,
        window: &mut Window,
    ) -> Vec<AnyElement> {
        let wanted = if strength > 0.0 {
            now.map(|(path, image)| {
                let key = key_of(&path);
                (key, for_cover(key, move || image.bytes.clone()))
            })
        } else {
            None
        };
        match wanted {
            // The new song's picture is ready: dissolve into it.
            Some((key, Some(path))) if self.current.as_ref().is_none_or(|(k, _)| *k != key) => {
                self.previous = self.current.take().map(|(_, p)| p);
                self.current = Some((key, path));
                self.since = Some(Instant::now());
            }
            // Still being made: keep the old one until it is.
            Some((_, None)) | Some(_) => {}
            // Nothing playing, no cover, or switched off: fade out.
            None => {
                if let Some((_, path)) = self.current.take() {
                    self.previous = Some(path);
                    self.since = Some(Instant::now());
                }
            }
        }
        let t = self
            .since
            .map(|since| (since.elapsed().as_secs_f32() / DISSOLVE.as_secs_f32()).min(1.0))
            .unwrap_or(1.0);
        if t < 1.0 {
            window.request_animation_frame();
        } else {
            self.previous = None;
            self.since = None;
        }
        if strength > 0.0 {
            self.shown = strength;
        }
        // Ease in and out.
        let t = t * t * (3.0 - 2.0 * t);
        let scale = window.scale_factor();
        let view = window.viewport_size();
        let size = (
            (f32::from(view.width) * scale).round() as u32,
            (f32::from(view.height) * scale).round() as u32,
        );
        let mut sources = Vec::new();
        let shown: Vec<PathBuf> = self
            .previous
            .iter()
            .chain(self.current.as_ref().map(|(_, p)| p))
            .cloned()
            .collect();
        let under = self.under.map(|u| {
            [
                (u.r * 255.0).round() as u8,
                (u.g * 255.0).round() as u8,
                (u.b * 255.0).round() as u8,
            ]
        });
        let mut all_baked = under.is_some();
        for (i, path) in shown.iter().enumerate() {
            let is_previous = i == 0 && self.previous.is_some();
            let laid = if is_previous { self.shown } else { strength };
            let bake = under.map(|u| (u, (laid * 1000.0).round() as u16));
            let picture = self.sharp_for(path, size, bake, window);
            all_baked &= picture.as_ref().is_some_and(|(_, exact)| *exact);
            sources.push(match picture {
                Some((picture, _)) => gpui::ImageSource::from(picture),
                // Until it is made: the small picture, stretched.
                None => gpui::ImageSource::from(path.clone()),
            });
        }
        self.forget_others(window);
        if all_baked && !sources.is_empty() {
            // Opaque, laid over the colour under them: the older one whole, the new one coming
            // in over it (or, switched off, the last one going).
            let count = sources.len();
            let going = self.current.is_none();
            return sources
                .into_iter()
                .enumerate()
                .map(|(i, source)| {
                    let opacity = if going {
                        1.0 - t
                    } else if count == 2 && i == 1 {
                        t
                    } else {
                        1.0
                    };
                    img(source)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Fill)
                        .rounded(crate::zoom::px(self.radius))
                        .opacity(opacity)
                        .into_any_element()
                })
                .collect();
        }
        let mut sources = sources.into_iter();
        let layer = |source: gpui::ImageSource, opacity: f32| {
            img(source)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill)
                .rounded(crate::zoom::px(self.radius))
                .opacity(opacity)
                .into_any_element()
        };
        let mut layers = Vec::new();
        if self.previous.is_some()
            && let Some(source) = sources.next()
        {
            layers.push(layer(source, self.shown * (1.0 - t)));
        }
        if self.current.is_some()
            && let Some(source) = sources.next()
        {
            layers.push(layer(source, strength * t));
        }
        layers
    }

    /// The picture for `path` at `size` screen pixels. While it is being made (on its own
    /// thread) the last one made for the song at another size stands in, or `None`; only one
    /// is made at a time, so dragging the window's edge does not start one per step.
    fn sharp_for(
        &mut self,
        path: &PathBuf,
        size: (u32, u32),
        bake: Option<([u8; 3], u16)>,
        window: &mut Window,
    ) -> Option<(std::sync::Arc<gpui::RenderImage>, bool)> {
        if size.0 == 0 || size.1 == 0 {
            return None;
        }
        let ready = |s: &Sharp| s.picture.lock().ok().and_then(|p| p.clone());
        if let Some(found) = self
            .sharp
            .iter()
            .find(|s| &s.path == path && s.size == size && s.bake == bake)
            && let Some(picture) = ready(found)
        {
            return Some((picture, true));
        }
        let busy = self
            .sharp
            .iter()
            .any(|s| &s.path == path && ready(s).is_none());
        // Another size or strength: right enough while the new one is made.
        let stand_in = self
            .sharp
            .iter()
            .rev()
            .filter(|s| &s.path == path && s.bake.is_some() == bake.is_some())
            .find_map(ready)
            .map(|p| (p, false));
        window.request_animation_frame();
        if busy {
            return stand_in;
        }
        let slot = std::sync::Arc::new(Mutex::new(None));
        let (source, done) = (path.clone(), slot.clone());
        std::thread::spawn(move || match image::open(&source) {
            Ok(small) => {
                let picture = sharpen(&small.to_rgba8(), size.0, size.1, bake);
                if let Ok(mut done) = done.lock() {
                    *done = Some(picture);
                }
            }
            Err(error) => log::warn!("glow {}: {error}", source.display()),
        });
        self.sharp.push(Sharp {
            path: path.clone(),
            size,
            bake,
            picture: slot,
        });
        stand_in
    }

    /// Lets go of the pictures no longer needed: other songs, and for each song every size but
    /// the newest one made (and one still being made).
    fn forget_others(&mut self, window: &mut Window) {
        let keep: Vec<PathBuf> = self
            .previous
            .iter()
            .chain(self.current.as_ref().map(|(_, p)| p))
            .cloned()
            .collect();
        let ready = |s: &Sharp| s.picture.lock().is_ok_and(|p| p.is_some());
        let mut kept: Vec<Sharp> = Vec::new();
        // Newest first.
        for sharp in self.sharp.drain(..).rev() {
            let wanted = keep.contains(&sharp.path)
                && (!ready(&sharp) || !kept.iter().any(|k| k.path == sharp.path && ready(k)));
            if wanted {
                kept.push(sharp);
            } else if let Some(old) = sharp.picture.lock().ok().and_then(|mut p| p.take()) {
                let _ = window.drop_image(old);
            }
        }
        kept.reverse();
        self.sharp = kept;
    }
}

/// The glow of a cover, made in the background the first time it is asked for.
pub fn for_cover(id: u64, bytes: impl FnOnce() -> Vec<u8>) -> Option<PathBuf> {
    let mut glows = GLOWS.lock().ok()?;
    if let Some(found) = glows.get(&id) {
        return found.clone();
    }
    let path = folder().join(format!("{id:016x}-10.png"));
    if path.is_file() {
        glows.insert(id, Some(path.clone()));
        return Some(path);
    }
    glows.insert(id, None);
    let bytes = bytes();
    std::thread::spawn(move || {
        let made = make(&bytes)
            .and_then(|picture| {
                std::fs::create_dir_all(folder())?;
                picture.save(&path)?;
                Ok(path)
            })
            .map_err(|e| log::warn!("glow: {e:#}"))
            .ok();
        if let Ok(mut glows) = GLOWS.lock() {
            glows.insert(id, made);
        }
        crate::spotify::changed();
    });
    None
}

fn to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

/// How bright the wash is (relative luminance): dark enough that white text stays easy to read
/// over it in the dark theme, light enough to show; the light theme draws it fainter.
const TARGET_LUMINANCE: f32 = 0.12;

/// White in the library's wash: silver, as light as it can be while white text stays readable
/// over it at the strongest setting.
const SILVER_LUMINANCE: f32 = 0.22;
/// White on the players (bar, strip, queue): lighter, as there it is drawn half strong and gone
/// before the middle, where the text is.
const WHITE_LUMINANCE: f32 = 1.0;

/// How much a white or pale pixel counts against a coloured one (whose weight goes up to 1):
/// enough that a white cover gives white, not so much that a small vivid mark on it is lost.
const WHITE_WEIGHT: f32 = 0.012;
/// How much of a cover has to be white or pale for white to be one of its colours.
const WHITE_SHARE: f32 = 0.2;
/// White beside a colour only on a cover mostly white: on a photo with some white in it, the
/// colour goes on both sides instead of half colour, half white.
const WHITE_SECOND_SHARE: f32 = 0.5;

/// How much stronger white is drawn on the players than a colour: at a colour's strength it
/// barely shows over the dark bar.
const WHITE_BOOST: f32 = 4.0;

/// How opaque the players draw `colour` at the strength `alpha` (a colour's): white more.
pub fn player_alpha(colour: gpui::Rgba, alpha: f32) -> f32 {
    let grey = (colour.r - colour.g).abs() < 0.02 && (colour.g - colour.b).abs() < 0.02;
    if grey && colour.r > 0.6 {
        (alpha * WHITE_BOOST).min(0.95)
    } else {
        alpha
    }
}

/// How strong a cover's colour is drawn at a player's edge: as strong as white is, for every
/// colour (chosen by Leo, 13 Dec).
pub fn edge_alpha(alpha: f32) -> f32 {
    let white = gpui::Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    player_alpha(white, alpha)
}

/// The same, `strength` times as strong (see [`edge_level`]; less while a colour dissolves):
/// never quite solid, which the fades could not be worked out from.
pub fn edge_drawn(alpha: f32, strength: f32) -> f32 {
    (edge_alpha(alpha) * strength).clamp(0.0, 0.96)
}

/// A colour coming in from one edge of a player: three fades stacked from the edge, ending
/// further and further in (`reach`, then `hold` of it, then `hold` of that), together
/// `alpha` at the edge. Full colour for a while, then a soft fade.
pub fn edge_layers(
    colour: gpui::Rgba,
    alpha: f32,
    reach: f32,
    hold: f32,
    from_right: bool,
) -> Vec<Layer> {
    let ends = [reach, reach * hold, reach * hold * hold];
    // Each layer weaker, so together they make `alpha` at the edge.
    let each = 1.0 - (1.0 - alpha).powf(1.0 / ends.len() as f32);
    ends.into_iter()
        .map(|end| Layer {
            colour,
            alpha: each,
            end,
            from_right,
        })
        .collect()
}

/// How strong the layers are together at `at` (0–1 of the width from the left).
pub fn layers_alpha_at(layers: &[Layer], at: f32) -> f32 {
    let clear: f32 = layers
        .iter()
        .map(|l| {
            let from_edge = if l.from_right { 1.0 - at } else { at };
            1.0 - l.alpha * (1.0 - from_edge / l.end.max(1e-3)).max(0.0)
        })
        .product();
    1.0 - clear
}

/// The theme for what sits over `colour` drawn at `drawn` over the player: dark text and icons
/// where the result is light (white, yellow, light blue…), the theme as it is otherwise.
pub fn ink_on(theme: &crate::theme::Theme, colour: gpui::Rgba, drawn: f32) -> crate::theme::Theme {
    let mut ink = *theme;
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance =
        |c: gpui::Rgba| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
    let under = luminance(colour) * drawn + luminance(theme.raised) * (1.0 - drawn);
    if drawn < 0.35 || under < 0.3 {
        return ink;
    }
    let dark = |a: f32| gpui::Rgba {
        r: 0.09,
        g: 0.07,
        b: 0.08,
        a,
    };
    ink.text = dark(0.92);
    ink.muted = dark(0.68);
    ink.faint = dark(0.45);
    ink.track = dark(0.22);
    ink.hover = dark(0.08);
    ink
}

/// One of a cover's colours.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tone {
    Hue([f32; 3]),
    /// White or pale grey.
    White,
}

fn grey(luminance: f32) -> Rgba<u8> {
    let c = to_srgb(luminance);
    Rgba([c, c, c, 255])
}

static COLOURS: Mutex<Option<HashMap<u64, Option<[gpui::Hsla; 2]>>>> = Mutex::new(None);

/// The two colours of a cover's glow, ready for a gradient (the strip mini player). Worked out
/// in the background the first time; until then `None`. A cover without colour gives `None`.
pub fn colours(id: u64, bytes: impl FnOnce() -> Vec<u8>) -> Option<[gpui::Hsla; 2]> {
    let mut map = COLOURS.lock().ok()?;
    let map = map.get_or_insert_with(HashMap::new);
    if let Some(found) = map.get(&id) {
        return *found;
    }
    map.insert(id, None);
    let bytes = bytes();
    std::thread::spawn(move || {
        let found = image::load_from_memory(&bytes).ok().and_then(|cover| {
            let colours = vivid_colours(&cover);
            let pick = |tone: Tone| {
                let Rgba([r, g, b, _]) = match tone {
                    Tone::Hue(c) => vivid(c),
                    Tone::White => grey(WHITE_LUMINANCE),
                };
                gpui::Hsla::from(gpui::Rgba {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: 1.0,
                })
            };
            match colours.as_slice() {
                [] => None,
                [one] => Some([pick(*one), pick(*one)]),
                [one, two, ..] => Some([pick(*one), pick(*two)]),
            }
        });
        if let Ok(mut map) = COLOURS.lock() {
            map.get_or_insert_with(HashMap::new).insert(id, found);
        }
        crate::spotify::changed();
    });
    None
}

/// The cover's most vivid colours: a hue that is both strong and present wins over large
/// plain areas, so a white cover with a pink and a blue mark gives pink and blue. White counts
/// too, with less weight: a white cover gives white, one with a small mark the mark and white.
/// Up to two colours, far enough apart; none for a dark or grey cover without colour.
fn vivid_colours(cover: &image::DynamicImage) -> Vec<Tone> {
    let small = cover.thumbnail_exact(48, 48).to_rgb8();
    // Twelve hue buckets and white: weight, and the colour summed by weight.
    const WHITE: usize = 12;
    let mut buckets = [(0.0f32, [0.0f32; 3]); 13];
    let mut total = 0.0;
    for pixel in small.pixels() {
        let [r, g, b] = pixel.0.map(|c| c as f32 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let chroma = max - min;
        total += 1.0;
        if chroma < 0.12 {
            if max >= 0.7 {
                buckets[WHITE].0 += WHITE_WEIGHT;
            }
            continue;
        }
        if max < 0.12 {
            continue;
        }
        let hue = if max == r {
            ((g - b) / chroma).rem_euclid(6.0)
        } else if max == g {
            (b - r) / chroma + 2.0
        } else {
            (r - g) / chroma + 4.0
        } * 60.0;
        let saturation = chroma / max;
        let weight = saturation * saturation * chroma;
        let bucket = &mut buckets[((hue / 30.0) as usize).min(11)];
        bucket.0 += weight;
        bucket.1[0] += r * weight;
        bucket.1[1] += g * weight;
        bucket.1[2] += b * weight;
    }
    let mut order: Vec<usize> = (0..13).collect();
    order.sort_by(|a, b| buckets[*b].0.total_cmp(&buckets[*a].0));
    // White needs about a fifth of the cover to count; a hue, about 1 % in colour.
    let enough = |i: usize| {
        if i == WHITE {
            buckets[i].0 / WHITE_WEIGHT >= total * WHITE_SHARE
        } else {
            buckets[i].0 >= total * 0.01
        }
    };
    let Some(first) = order.iter().copied().find(|&i| enough(i)) else {
        return Vec::new();
    };
    let colour = |i: usize| {
        if i == WHITE {
            Tone::White
        } else {
            Tone::Hue(buckets[i].1.map(|c| c / buckets[i].0))
        }
    };
    let mut out = vec![colour(first)];
    // White is apart from every hue; hues need two buckets between them.
    let apart = |a: usize, b: usize| {
        if a == WHITE || b == WHITE {
            return a != b;
        }
        let d = a.abs_diff(b);
        d.min(12 - d) >= 2
    };
    if let Some(&second) = order[1..].iter().find(|&&i| {
        apart(i, first)
            && (i != WHITE || buckets[i].0 / WHITE_WEIGHT >= total * WHITE_SECOND_SHARE)
            && buckets[i].0 >= buckets[first].0 * 0.12
    }) {
        out.push(colour(second));
    }
    out
}

/// The colour made vivid (strong saturation) and brought to the wash's brightness.
fn vivid(rgb: [f32; 3]) -> Rgba<u8> {
    let [r, g, b] = rgb;
    let max = r.max(g).max(b).max(1e-4);
    let min = r.min(g).min(b);
    // Push the saturation up to at least 0.8, keeping the hue.
    let saturation = ((max - min) / max).max(0.8);
    let stretch = |c: f32| {
        let t = if max - min > 1e-4 {
            (c - min) / (max - min)
        } else {
            0.0
        };
        max * (1.0 - saturation * (1.0 - t))
    };
    let (lr, lg, lb) = (
        to_linear((stretch(r) * 255.0) as u8),
        to_linear((stretch(g) * 255.0) as u8),
        to_linear((stretch(b) * 255.0) as u8),
    );
    let y = (0.2126 * lr + 0.7152 * lg + 0.0722 * lb).max(1e-4);
    let k = TARGET_LUMINANCE / y;
    Rgba([to_srgb(lr * k), to_srgb(lg * k), to_srgb(lb * k), 255])
}

/// A wash of the cover's most vivid colours over the whole window: one on the left, one on the
/// right (or one everywhere), strongest at the top and gone by the bottom, with no edge
/// anywhere. Always dark enough to read white text on it. White gives silver; a dark cover
/// without colour a faint grey.
fn make(bytes: &[u8]) -> anyhow::Result<RgbaImage> {
    let cover = image::load_from_memory(bytes)?;
    let colours = vivid_colours(&cover);
    let wash = |tone: &Tone| match tone {
        Tone::Hue(c) => vivid(*c),
        Tone::White => grey(SILVER_LUMINANCE),
    };
    let (row, strength) = match colours.as_slice() {
        [] => (vec![grey(TARGET_LUMINANCE); 2], 0.35),
        [one] => (vec![wash(one); 2], 1.0),
        [one, two, ..] => (vec![wash(one), wash(two)], 1.0),
    };
    let mut seed = RgbaImage::new(2, 1);
    seed.put_pixel(0, 0, row[0]);
    seed.put_pixel(1, 0, row[1]);
    let spread = imageops::resize(&seed, WIDTH, HEIGHT, imageops::FilterType::Triangle);
    let mut soft = imageops::blur(&spread, 22.0);
    for (_, y, pixel) in soft.enumerate_pixels_mut() {
        let t = (y as f32 / (HEIGHT as f32 * 0.85)).min(1.0);
        // Smooth from full at the top to nothing at 85 % of the height.
        let fade = (1.0 - t * t * (3.0 - 2.0 * t)) * strength;
        // No noise here: this small picture is stretched over the window, and noise stretched
        // turns into blotches. `sharpen` mixes the shades at the window's own size instead.
        let Rgba([r, g, b, _]) = *pixel;
        let alpha = (fade * 255.0).round().clamp(0.0, 255.0) as u8;
        *pixel = Rgba([r, g, b, alpha]);
    }
    Ok(soft)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_strength_of_the_players_can_be_drawn() {
        for level in 0..=3 {
            let drawn = edge_drawn(0.5, edge_level(level));
            assert!((0.0..1.0).contains(&drawn));
            for layer in edge_layers(gpui::rgb(0xff0000), drawn, 0.4, 0.6, false) {
                assert!(
                    (0.0..1.0).contains(&layer.alpha),
                    "{level}: {}",
                    layer.alpha
                );
            }
        }
        assert!(edge_drawn(0.5, edge_level(1)) < edge_drawn(0.5, edge_level(2)));
        assert!(edge_drawn(0.5, edge_level(2)) < edge_drawn(0.5, edge_level(3)));
    }

    #[test]
    fn the_glow_covers_the_top_and_fades_down() {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            64,
            64,
            image::Rgb([200, 40, 180]),
        ))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
        let glow = make(&png).unwrap();
        assert_eq!(glow.dimensions(), (WIDTH, HEIGHT));
        // Full across the top, edge to edge; nothing at the bottom.
        assert!(glow.get_pixel(0, 0)[3] > 240);
        assert!(glow.get_pixel(WIDTH - 1, 0)[3] > 240);
        assert_eq!(glow.get_pixel(WIDTH / 2, HEIGHT - 1)[3], 0);
    }

    fn cover(colour: [u8; 3]) -> Vec<u8> {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(32, 32, image::Rgb(colour)))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png
    }

    #[test]
    fn small_vivid_marks_win_over_white() {
        // White cover with a pink mark on the left and a blue one on the right.
        let mut picture = image::RgbImage::from_pixel(60, 60, image::Rgb([245, 245, 245]));
        for y in 20..32 {
            for x in 4..14 {
                picture.put_pixel(x, y, image::Rgb([240, 60, 160]));
            }
            for x in 46..56 {
                picture.put_pixel(x, y, image::Rgb([40, 150, 240]));
            }
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(picture)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let glow = make(&png).unwrap();
        let Rgba([lr, lg, lb, la]) = *glow.get_pixel(0, 0);
        let Rgba([rr, rg, rb, _]) = *glow.get_pixel(WIDTH - 1, 0);
        // One side pink (red and blue over green), the other blue.
        let pinkish = (lr > lg && lb > lg) || (rr > rg && rb > rg);
        let bluish = (lb > lr && lb > lg) || (rb > rr && rb > rg);
        assert!(pinkish && bluish, "{:?} {:?}", (lr, lg, lb), (rr, rg, rb));
        assert!(la > 200, "a vivid cover gives the full wash");
    }

    #[test]
    fn white_text_stays_readable_on_any_cover() {
        // Light grey and bright yellow covers are the hard ones.
        let ground = to_linear(0x16);
        for colour in [
            [200, 200, 200],
            [250, 240, 40],
            [255, 255, 255],
            [20, 20, 20],
        ] {
            let glow = make(&cover(colour)).unwrap();
            let Rgba([r, g, b, a]) = *glow.get_pixel(WIDTH / 2, 0);
            let y = 0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b);
            // Drawn at the strongest setting over the dark theme's ground.
            let alpha = a as f32 / 255.0 * strength(3, true);
            let under = y * alpha + ground * (1.0 - alpha);
            let contrast = 1.05 / (under + 0.05);
            assert!(contrast >= 4.5, "{colour:?}: contrast {contrast}");
            if colour == [20, 20, 20] {
                assert!(a < 120, "a dark grey cover gives only a hint ({a})");
            }
        }
    }

    #[test]
    fn white_counts_as_a_colour() {
        let tones =
            |picture: image::RgbImage| vivid_colours(&image::DynamicImage::ImageRgb8(picture));
        let plain =
            |colour: [u8; 3]| tones(image::RgbImage::from_pixel(48, 48, image::Rgb(colour)));
        assert_eq!(plain([255, 255, 255]), vec![Tone::White]);
        // Mostly white with a big dark figure (a photo on white): still white.
        let mut photo = image::RgbImage::from_pixel(48, 48, image::Rgb([250, 250, 250]));
        for y in 8..48 {
            for x in 14..34 {
                photo.put_pixel(x, y, image::Rgb([30, 28, 26]));
            }
        }
        assert_eq!(
            vivid_colours(&image::DynamicImage::ImageRgb8(photo)),
            vec![Tone::White]
        );
        assert_eq!(plain([210, 210, 205]), vec![Tone::White]);
        // A dark photo with some white and yellow writing: the yellow alone.
        let mut photo = image::RgbImage::from_pixel(48, 48, image::Rgb([25, 25, 25]));
        for y in 0..16 {
            for x in 0..48 {
                photo.put_pixel(x, y, image::Rgb([245, 245, 245]));
            }
        }
        for y in 40..46 {
            for x in 4..30 {
                photo.put_pixel(x, y, image::Rgb([240, 200, 20]));
            }
        }
        assert!(
            matches!(tones(photo)[..], [Tone::Hue(_)]),
            "white should not share a cover that is mostly not white"
        );
        assert!(plain([20, 20, 20]).is_empty());
        assert!(plain([120, 120, 120]).is_empty());
        assert!(matches!(plain([250, 240, 40])[..], [Tone::Hue(_)]));
        // A white cover with a small red mark: both, one on each side.
        let mut picture = image::RgbImage::from_pixel(60, 60, image::Rgb([245, 245, 245]));
        for y in 0..6 {
            for x in 0..12 {
                picture.put_pixel(x, y, image::Rgb([230, 30, 40]));
            }
        }
        let found = tones(picture);
        assert!(
            matches!(
                found[..],
                [Tone::Hue(_), Tone::White] | [Tone::White, Tone::Hue(_)]
            ),
            "{found:?}"
        );
    }
}

/// A small glow picture stretched to `width` × `height` screen pixels, smoothly, then each
/// pixel rounded up or down at random in proportion (dithering), so a slow, dark fade shows
/// neither steps nor blotches.
pub fn sharpen(
    small: &RgbaImage,
    width: u32,
    height: u32,
    bake: Option<([u8; 3], u16)>,
) -> std::sync::Arc<gpui::RenderImage> {
    let (sw, sh) = small.dimensions();
    let at = |n: u32, of: u32, small: u32| {
        let f = ((n as f32 + 0.5) * small as f32 / of as f32 - 0.5).clamp(0.0, (small - 1) as f32);
        let lo = f.floor() as u32;
        (lo, (lo + 1).min(small - 1), f - lo as f32)
    };
    let xs: Vec<(u32, u32, f32)> = (0..width).map(|x| at(x, width, sw)).collect();
    let mut seed: u32 = 0x2545_f491;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let strength = crate::tune::value("dither", 1.0);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        let (y0, y1, ty) = at(y, height, sh);
        for (x, &(x0, x1, tx)) in xs.iter().enumerate() {
            let p = |x: u32, y: u32| small.get_pixel(x, y).0;
            let (a, b, c, d) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
            let mix = |k: usize| {
                let top = a[k] as f32 * (1.0 - tx) + b[k] as f32 * tx;
                let bottom = c[k] as f32 * (1.0 - tx) + d[k] as f32 * tx;
                top * (1.0 - ty) + bottom * ty
            };
            let noise = (random() - 0.5) * strength;
            let shade = |v: f32| (v + noise).round().clamp(0.0, 255.0) as u8;
            let i = (y as usize * width as usize + x) * 4;
            let (r, g, b, a) = (mix(0), mix(1), mix(2), mix(3));
            // gpui wants BGRA.
            match bake {
                // Laid over the colour under it, opaque: the final shade, rounded once here.
                Some((under, laid)) => {
                    let a = a / 255.0 * laid as f32 / 1000.0;
                    let over = |c: f32, u: u8| c * a + u as f32 * (1.0 - a);
                    pixels[i] = shade(over(b, under[2]));
                    pixels[i + 1] = shade(over(g, under[1]));
                    pixels[i + 2] = shade(over(r, under[0]));
                    pixels[i + 3] = 255;
                }
                None => {
                    pixels[i] = shade(b);
                    pixels[i + 1] = shade(g);
                    pixels[i + 2] = shade(r);
                    pixels[i + 3] = shade(a);
                }
            }
        }
    }
    let buffer = RgbaImage::from_raw(width, height, pixels).unwrap_or_default();
    std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buffer)]))
}

/// One colour fading from an edge of a bar: `alpha` at the edge, gone at `end` (a fraction of
/// the width), as a straight-line gradient.
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub colour: gpui::Rgba,
    pub alpha: f32,
    pub end: f32,
    pub from_right: bool,
}

/// What a set of layers at a size looks like, to know when the picture must be made again.
pub fn fade_key(layers: &[Layer], width: u32, height: u32) -> String {
    let mut key = format!("{width}x{height}");
    for l in layers {
        key += &format!(
            ";{:.3},{:.3},{:.3},{:.3},{:.4},{}",
            l.colour.r, l.colour.g, l.colour.b, l.alpha, l.end, l.from_right
        );
    }
    key
}

/// The layers drawn as a picture of exactly `width` × `height` screen pixels. A screen has only
/// 256 shades a colour, so a long, gentle gradient shows steps; here each pixel is worked out
/// exactly and rounded up or down at random in proportion (dithering), which leaves no steps
/// and no grain to see.
pub fn fade_picture(
    width: u32,
    height: u32,
    layers: &[Layer],
    under: Option<gpui::Rgba>,
) -> std::sync::Arc<gpui::RenderImage> {
    // One column at a time: the layers over each other, premultiplied.
    let columns: Vec<[f32; 4]> = (0..width)
        .map(|x| {
            let at = (x as f32 + 0.5) / width as f32;
            let mut out = [0.0f32; 4];
            for l in layers {
                let t = if l.from_right { 1.0 - at } else { at };
                let a = if l.end > 0.0 {
                    l.alpha * (1.0 - t / l.end).max(0.0)
                } else {
                    0.0
                };
                let keep = 1.0 - a;
                out = [
                    l.colour.r * a + out[0] * keep,
                    l.colour.g * a + out[1] * keep,
                    l.colour.b * a + out[2] * keep,
                    a + out[3] * keep,
                ];
            }
            out
        })
        .collect();
    let mut seed: u32 = 0x9e37_79b9;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let strength = crate::tune::value("dither", 1.0);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = columns[x as usize];
            // Over a solid colour: the final shade, opaque, rounded only here.
            let [r, g, b, a] = match under {
                Some(u) => [
                    r + u.r * (1.0 - a),
                    g + u.g * (1.0 - a),
                    b + u.b * (1.0 - a),
                    1.0,
                ],
                None => [r, g, b, a],
            };
            let straight = |c: f32| if a > 0.0 { c / a } else { 0.0 };
            // One random nudge for the whole pixel, within half a shade: each value rounds up
            // or down at random in proportion, and the channels move together, so no coloured
            // speckles.
            let noise = (random() - 0.5) * strength;
            let shade = |v: f32| (v * 255.0 + noise).round().clamp(0.0, 255.0) as u8;
            let i = ((y * width + x) * 4) as usize;
            // gpui wants BGRA.
            pixels[i] = shade(straight(b));
            pixels[i + 1] = shade(straight(g));
            pixels[i + 2] = shade(straight(r));
            pixels[i + 3] = shade(a);
        }
    }
    let buffer = image::RgbaImage::from_raw(width, height, pixels).unwrap_or_default();
    std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buffer)]))
}

/// How long colours must stay put before their fade is worked out to the pixel.
const FADE_SETTLE: Duration = Duration::from_millis(150);

/// A fade worked out to the pixel, kept until the colours or the size change.
#[derive(Default)]
pub struct FadeCache {
    done: Option<(String, std::sync::Arc<gpui::RenderImage>)>,
    /// Colours waiting to settle, and since when.
    wait: Option<(String, std::time::Instant)>,
}

impl FadeCache {
    /// The picture for these layers at `width` × `height` screen pixels, once they have stayed
    /// the same a moment; `None` meanwhile (a dissolve between songs: gradients stand in).
    pub fn get<V: 'static>(
        &mut self,
        layers: &[Layer],
        under: Option<gpui::Rgba>,
        width: u32,
        height: u32,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<V>,
    ) -> Option<std::sync::Arc<gpui::RenderImage>> {
        if layers.is_empty() || width == 0 || height == 0 {
            return None;
        }
        let key = format!(
            "{};{};{:?}",
            fade_key(layers, width, height),
            crate::tune::value("dither", 1.0),
            under.map(|u| (
                (u.r * 255.0) as u8,
                (u.g * 255.0) as u8,
                (u.b * 255.0) as u8
            ))
        );
        if let Some((done, picture)) = &self.done
            && *done == key
        {
            return Some(picture.clone());
        }
        match &self.wait {
            Some((waiting, since)) if *waiting == key => {
                if since.elapsed() < FADE_SETTLE {
                    return None;
                }
            }
            _ => {
                self.wait = Some((key, std::time::Instant::now()));
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor()
                        .timer(FADE_SETTLE + Duration::from_millis(20))
                        .await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
                return None;
            }
        }
        let picture = fade_picture(width, height, layers, under);
        if let Some((_, old)) = self.done.replace((key, picture.clone())) {
            let _ = window.drop_image(old);
        }
        Some(picture)
    }
}
