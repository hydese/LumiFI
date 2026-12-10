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

/// Over a white or pale grey cover the players turn light: a pale grey base with white coming in
/// from the ends, as a coloured cover's colours come in on the dark base.
pub const LIGHT_BASE: gpui::Rgba = gpui::Rgba {
    r: 0.878,
    g: 0.878,
    b: 0.871,
    a: 1.0,
};
pub const LIGHT_GLOW: gpui::Rgba = gpui::Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};
/// How strong the white is at the ends (the colours are 0.5: white on pale grey needs more).
pub const LIGHT_GLOW_ALPHA: f32 = 0.95;

/// [`strength`] for the cover playing: a light cover without colour gives a grey wash, which on
/// the light theme would only look like dirt, so there it is barely drawn.
pub fn strength_now(
    level: u8,
    dark: bool,
    playback: &gpui::Entity<Playback>,
    cx: &gpui::App,
) -> f32 {
    let strength = strength(level, dark);
    if !dark && light_now(playback, cx) {
        strength * 0.3
    } else {
        strength
    }
}

/// Whether the cover playing is light and without colour (white, grey), with the cover colour
/// setting on: then the players turn light, with dark text, instead of staying dark.
pub fn light_now(playback: &gpui::Entity<Playback>, cx: &gpui::App) -> bool {
    if crate::settings::settings(cx).read(cx).value.cover_glow == 0 {
        return false;
    }
    playing(playback, cx)
        .is_some_and(|(path, cover)| is_light(key_of(&path), move || cover.bytes.clone()))
}

static LIGHT: Mutex<Option<HashMap<u64, bool>>> = Mutex::new(None);

/// Whether a cover is light and without colour; worked out in the background the first time,
/// until then `false`.
pub fn is_light(id: u64, bytes: impl FnOnce() -> Vec<u8>) -> bool {
    let Ok(mut map) = LIGHT.lock() else {
        return false;
    };
    let map = map.get_or_insert_with(HashMap::new);
    if let Some(found) = map.get(&id) {
        return *found;
    }
    map.insert(id, false);
    let bytes = bytes();
    std::thread::spawn(move || {
        let light = image::load_from_memory(&bytes)
            .map(|cover| light_without_colour(&cover))
            .unwrap_or(false);
        if light {
            if let Ok(mut map) = LIGHT.lock() {
                map.get_or_insert_with(HashMap::new).insert(id, true);
            }
            crate::spotify::changed();
        }
    });
    false
}

/// Average brightness (relative luminance) above which a cover counts as light: about #aaa.
const LIGHT_COVER: f32 = 0.4;

/// A white or pale grey cover: no colour of its own, and light on average.
fn light_without_colour(cover: &image::DynamicImage) -> bool {
    if !vivid_colours(cover).is_empty() {
        return false;
    }
    let small = cover.thumbnail_exact(24, 24).to_rgb8();
    let count = small.pixels().len().max(1) as f32;
    let sum: f32 = small
        .pixels()
        .map(|p| {
            let [r, g, b] = p.0;
            0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b)
        })
        .sum();
    sum / count >= LIGHT_COVER
}

/// The key a track's glow is kept under.
pub fn key_of(path: &std::path::Path) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault};
    BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().hash_one(path)
}

/// The song playing and its cover, for [`Fade::layers`].
pub fn playing(
    playback: &gpui::Entity<Playback>,
    cx: &gpui::App,
) -> Option<(PathBuf, std::sync::Arc<gpui::Image>)> {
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
        let layer = |path: &PathBuf, opacity: f32| {
            img(path.clone())
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill)
                .rounded(gpui::px(self.radius))
                .opacity(opacity)
                .into_any_element()
        };
        let mut layers = Vec::new();
        if let Some(path) = &self.previous {
            layers.push(layer(path, self.shown * (1.0 - t)));
        }
        if let Some((_, path)) = &self.current {
            layers.push(layer(path, strength * t));
        }
        layers
    }
}

/// The glow of a cover, made in the background the first time it is asked for.
pub fn for_cover(id: u64, bytes: impl FnOnce() -> Vec<u8>) -> Option<PathBuf> {
    let mut glows = GLOWS.lock().ok()?;
    if let Some(found) = glows.get(&id) {
        return found.clone();
    }
    let path = folder().join(format!("{id:016x}-6.png"));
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

/// The silver of a light cover without colour: as light as it can be while white text stays
/// readable over it at the strongest setting.
const SILVER_LUMINANCE: f32 = 0.22;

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
            let pick = |c: [f32; 3]| {
                let Rgba([r, g, b, _]) = vivid(c);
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
/// plain areas, so a white cover with a pink and a blue mark gives pink and blue. Up to two
/// colours, far enough apart in hue; none for a cover without colour.
fn vivid_colours(cover: &image::DynamicImage) -> Vec<[f32; 3]> {
    let small = cover.thumbnail_exact(48, 48).to_rgb8();
    // Twelve hue buckets: weight, and the colour summed by weight.
    let mut buckets = [(0.0f32, [0.0f32; 3]); 12];
    let mut total = 0.0;
    for pixel in small.pixels() {
        let [r, g, b] = pixel.0.map(|c| c as f32 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let chroma = max - min;
        total += 1.0;
        if max < 0.12 || chroma < 0.12 {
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
    let mut order: Vec<usize> = (0..12).collect();
    order.sort_by(|a, b| buckets[*b].0.total_cmp(&buckets[*a].0));
    // Less than about 1 % of the cover in colour: it has none.
    let first = order[0];
    if buckets[first].0 < total * 0.01 {
        return Vec::new();
    }
    let colour = |i: usize| buckets[i].1.map(|c| c / buckets[i].0);
    let mut out = vec![colour(first)];
    let apart = |a: usize, b: usize| {
        let d = a.abs_diff(b);
        d.min(12 - d) >= 2
    };
    if let Some(&second) = order[1..]
        .iter()
        .find(|&&i| apart(i, first) && buckets[i].0 >= buckets[first].0 * 0.12)
    {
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
/// anywhere. Always dark enough to read white text on it. A light cover without colour gives
/// silver; a dark one a faint grey.
fn make(bytes: &[u8]) -> anyhow::Result<RgbaImage> {
    let cover = image::load_from_memory(bytes)?;
    let colours = vivid_colours(&cover);
    let (row, strength) = match colours.as_slice() {
        [] if light_without_colour(&cover) => {
            let silver = to_srgb(SILVER_LUMINANCE);
            (vec![Rgba([silver, silver, silver, 255]); 2], 1.0)
        }
        [] => {
            let grey = to_srgb(TARGET_LUMINANCE);
            (vec![Rgba([grey, grey, grey, 255]); 2], 0.35)
        }
        [one] => (vec![vivid(*one); 2], 1.0),
        [one, two, ..] => (vec![vivid(*one), vivid(*two)], 1.0),
    };
    let mut seed = RgbaImage::new(2, 1);
    seed.put_pixel(0, 0, row[0]);
    seed.put_pixel(1, 0, row[1]);
    let spread = imageops::resize(&seed, WIDTH, HEIGHT, imageops::FilterType::Triangle);
    let mut soft = imageops::blur(&spread, 22.0);
    for (x, y, pixel) in soft.enumerate_pixels_mut() {
        let t = (y as f32 / (HEIGHT as f32 * 0.85)).min(1.0);
        // Smooth from full at the top to nothing at 85 % of the height.
        let fade = (1.0 - t * t * (3.0 - 2.0 * t)) * strength;
        // A dark colour fading slowly has few 8-bit steps, which show as bands: a little noise
        // under one step spreads each band's edge so the eye sees a smooth slope.
        let noise = |salt: u32| dither(x, y, salt);
        let Rgba([r, g, b, _]) = *pixel;
        let channel = |c: u8, salt: u32| (c as f32 + noise(salt)).round().clamp(0.0, 255.0) as u8;
        let alpha = if fade <= 0.0 {
            0
        } else {
            (fade * 255.0 + noise(3)).round().clamp(0.0, 255.0) as u8
        };
        *pixel = Rgba([channel(r, 0), channel(g, 1), channel(b, 2), alpha]);
    }
    Ok(soft)
}

/// Noise between -1 and 1 (triangular, so it averages out), the same for the same pixel.
fn dither(x: u32, y: u32, salt: u32) -> f32 {
    let hash = |n: u32| {
        let mut h = n.wrapping_mul(0x9E37_79B1) ^ (n >> 15);
        h = h.wrapping_mul(0x85EB_CA77);
        h ^= h >> 13;
        (h & 0xFFFF) as f32 / 65535.0
    };
    let seed =
        x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ salt.wrapping_mul(83_492_791);
    hash(seed) + hash(seed ^ 0x5bd1_e995) - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn white_and_pale_covers_are_light() {
        let light = |colour: [u8; 3]| {
            light_without_colour(&image::load_from_memory(&cover(colour)).unwrap())
        };
        assert!(light([255, 255, 255]));
        assert!(light([210, 210, 205]));
        assert!(!light([20, 20, 20]));
        assert!(!light([120, 120, 120]));
        assert!(!light([250, 240, 40]), "a coloured cover keeps its colour");
        // A white cover with a big black figure on it still counts.
        let mut picture = image::RgbImage::from_pixel(60, 60, image::Rgb([240, 240, 238]));
        for y in 20..50 {
            for x in 22..38 {
                picture.put_pixel(x, y, image::Rgb([15, 15, 15]));
            }
        }
        assert!(light_without_colour(&image::DynamicImage::ImageRgb8(
            picture
        )));
    }
}
