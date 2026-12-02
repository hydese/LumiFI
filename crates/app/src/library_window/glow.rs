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

/// The song playing and its cover, for [`Fade::layers`].
pub fn playing(
    playback: &gpui::Entity<Playback>,
    cx: &gpui::App,
) -> Option<(PathBuf, std::sync::Arc<gpui::Image>)> {
    let now = playback.read(cx).now()?;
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
                let key = {
                    use std::hash::{BuildHasher, BuildHasherDefault};
                    BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default()
                        .hash_one(&path)
                };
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
    let path = folder().join(format!("{id:016x}-3.png"));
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

/// A wash of the cover's colours over the whole window: strongest at the top, gone by the
/// bottom, with no edge anywhere. Every colour is brought to the same brightness, so a pale or
/// grey cover never washes the text out; covers with little colour give only a hint of it.
fn make(bytes: &[u8]) -> anyhow::Result<RgbaImage> {
    let cover = image::load_from_memory(bytes)?;
    let mut small = cover.thumbnail_exact(6, 4).to_rgba8();
    let mut chroma_sum = 0.0;
    for pixel in small.pixels_mut() {
        let Rgba([r, g, b, _]) = *pixel;
        let max = r.max(g).max(b) as f32 / 255.0;
        let min = r.min(g).min(b) as f32 / 255.0;
        chroma_sum += max - min;
        let (lr, lg, lb) = (to_linear(r), to_linear(g), to_linear(b));
        let y = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
        let k = if y > 0.0005 {
            TARGET_LUMINANCE / y
        } else {
            0.0
        };
        let (lr, lg, lb) = if k > 0.0 {
            (lr * k, lg * k, lb * k)
        } else {
            (TARGET_LUMINANCE, TARGET_LUMINANCE, TARGET_LUMINANCE)
        };
        *pixel = Rgba([to_srgb(lr), to_srgb(lg), to_srgb(lb), 255]);
    }
    // Grey, black-and-white covers: a hint; colourful ones: full.
    let chroma = chroma_sum / 24.0;
    let strength = (0.3 + chroma * 2.2).min(1.0);
    let spread = imageops::resize(&small, WIDTH, HEIGHT, imageops::FilterType::Triangle);
    let mut soft = imageops::blur(&spread, 22.0);
    for (_, y, pixel) in soft.enumerate_pixels_mut() {
        let t = (y as f32 / (HEIGHT as f32 * 0.85)).min(1.0);
        // Smooth from full at the top to nothing at 85 % of the height.
        let fade = (1.0 - t * t * (3.0 - 2.0 * t)) * strength;
        let Rgba([r, g, b, _]) = *pixel;
        *pixel = Rgba([r, g, b, (fade * 255.0) as u8]);
    }
    Ok(soft)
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
    fn white_text_stays_readable_on_any_cover() {
        // Light grey and bright yellow covers are the hard ones.
        for colour in [
            [200, 200, 200],
            [250, 240, 40],
            [255, 255, 255],
            [20, 20, 20],
        ] {
            let glow = make(&cover(colour)).unwrap();
            let Rgba([r, g, b, a]) = *glow.get_pixel(WIDTH / 2, 0);
            let y = 0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b);
            assert!(y < 0.14, "{colour:?}: luminance {y}");
            if colour[0] == colour[1] && colour[1] == colour[2] {
                assert!(a < 120, "a grey cover gives only a hint ({a})");
            }
        }
    }
}
