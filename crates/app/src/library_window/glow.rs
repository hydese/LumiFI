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
    let path = folder().join(format!("{id:016x}.png"));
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

/// A soft cloud of the cover's colours, see-through towards the edges.
fn make(bytes: &[u8]) -> anyhow::Result<RgbaImage> {
    let cover = image::load_from_memory(bytes)?;
    let small = cover.thumbnail_exact(12, 8).to_rgba8();
    let spread = imageops::resize(&small, WIDTH, HEIGHT, imageops::FilterType::Triangle);
    let mut soft = imageops::blur(&spread, 18.0);
    let (cx, cy) = (WIDTH as f32 * 0.42, HEIGHT as f32 * 0.38);
    for (x, y, pixel) in soft.enumerate_pixels_mut() {
        let dx = (x as f32 - cx) / (WIDTH as f32 * 0.58);
        let dy = (y as f32 - cy) / (HEIGHT as f32 * 0.62);
        let d = (dx * dx + dy * dy).sqrt().min(1.0);
        let fade = (1.0 - d).powf(1.6);
        let Rgba([r, g, b, _]) = *pixel;
        *pixel = Rgba([r, g, b, (fade * 255.0) as u8]);
    }
    Ok(soft)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glow_fades_out_at_the_edges() {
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
        assert!(glow.get_pixel(WIDTH * 42 / 100, HEIGHT * 38 / 100)[3] > 200);
        assert_eq!(glow.get_pixel(WIDTH - 1, HEIGHT - 1)[3], 0);
    }
}
