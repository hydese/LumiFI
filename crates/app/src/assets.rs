//! Icons compiled into the binary, so LumiFi is a single file.

use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$(
            (concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg"))),
        )*]
    };
}

static ICONS: &[(&str, &[u8])] = icons![
    "album",
    "artist",
    "back",
    "check",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "chevron-up",
    "clock",
    "close",
    "computer",
    "devices",
    "download",
    "edit",
    "eq",
    "expand",
    "external",
    "folder",
    "grid",
    "grip",
    "heart",
    "heart-filled",
    "home",
    "info",
    "mic",
    "minimize",
    "more",
    "next",
    "note",
    "pause",
    "people",
    "phone",
    "pin",
    "play",
    "play-next",
    "playlist",
    "plug",
    "plus",
    "previous",
    "queue",
    "refresh",
    "repeat",
    "repeat-one",
    "search",
    "settings",
    "shuffle",
    "speaker",
    "sun",
    "trash",
    "triangle-down",
    "triangle-up",
    "tv",
    "volume",
    "volume-off",
    "waves",
    "win-close",
    "win-max",
    "win-min",
    "win-restore",
];

/// One of the icons' SVG text, by name ("play"), for drawing outside gpui (skin previews).
pub fn icon_svg(name: &str) -> Option<&'static [u8]> {
    let path = format!("icons/{name}.svg");
    ICONS.iter().find(|(n, _)| *n == path).map(|(_, b)| *b)
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_an_svg() {
        for (name, bytes) in ICONS {
            let text = std::str::from_utf8(bytes).unwrap();
            assert!(text.starts_with("<svg"), "{name} is not an SVG");
        }
        assert!(Assets.load("icons/play.svg").unwrap().is_some());
        assert!(Assets.load("icons/missing.svg").unwrap().is_none());
    }
}
