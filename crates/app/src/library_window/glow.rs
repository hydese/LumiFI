//! The colour of the cover playing, behind the library (the "Copertina" design).
//!
//! It costs nothing per frame: once per cover, in the background, the cover is shrunk to a few
//! pixels, blurred, spread over a large picture and faded out towards the edges, and saved as a
//! PNG in the cache. The library then draws that picture like any other image.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use image::{Rgba, RgbaImage, imageops};

/// The picture's size; drawn larger, it stays soft.
const WIDTH: u32 = 360;
const HEIGHT: u32 = 240;

/// Cover id → the glow picture (`None` while it is being made or if it failed).
static GLOWS: LazyLock<Mutex<HashMap<u64, Option<PathBuf>>>> = LazyLock::new(Mutex::default);

fn folder() -> PathBuf {
    crate::settings::Paths::cache_dir().join("glow")
}

/// The glow of a cover, made in the background the first time it is asked for.
pub fn for_cover(id: u64, bytes: impl FnOnce() -> Vec<u8>) -> Option<PathBuf> {
    let mut glows = GLOWS.lock().ok()?;
    if let Some(found) = glows.get(&id) {
        return found.clone();
    }
    let path = folder().join(format!("{id:016x}-2.png"));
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

/// A wash of the cover's colours over the whole window: strongest at the top, gone by the
/// bottom, with no edge anywhere. Dark covers are brightened so the colour shows.
fn make(bytes: &[u8]) -> anyhow::Result<RgbaImage> {
    let cover = image::load_from_memory(bytes)?;
    let mut small = cover.thumbnail_exact(6, 4).to_rgba8();
    for pixel in small.pixels_mut() {
        let Rgba([r, g, b, _]) = *pixel;
        let max = r.max(g).max(b).max(1) as f32;
        // Bring the brightest channel up to at least 190, keeping the hue.
        let lift = (190.0 / max).max(1.0);
        let vivid = |c: u8| ((c as f32 * lift).min(255.0)) as u8;
        *pixel = Rgba([vivid(r), vivid(g), vivid(b), 255]);
    }
    let spread = imageops::resize(&small, WIDTH, HEIGHT, imageops::FilterType::Triangle);
    let mut soft = imageops::blur(&spread, 22.0);
    for (_, y, pixel) in soft.enumerate_pixels_mut() {
        let t = (y as f32 / (HEIGHT as f32 * 0.85)).min(1.0);
        // Smooth from full at the top to nothing at 85 % of the height.
        let fade = 1.0 - t * t * (3.0 - 2.0 * t);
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
}
