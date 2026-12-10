//! LumiFi colours: LumiPDF's palette (the Lumi family's reference, see docs/FAMIGLIA-LUMI.md)
//! with LumiFi's own red-orange accent #F0613D. The user picks system, light or dark in
//! Settings › Aspetto.

use gpui::{App, Rgba, Window, WindowAppearance, rgb, rgba};
use serde::{Deserialize, Serialize};

/// The accent: same saturation and lightness as LumiPDF's blue, opposite hue.
pub const ACCENT: u32 = 0xF0613D;
/// Icons and text drawn on the accent.
pub const ON_ACCENT: u32 = 0x111111;

/// Which colours the app uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    /// Follow the system's light or dark setting.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy)]
pub struct Theme {
    /// The dark palette is in use.
    pub dark: bool,
    /// Window background.
    pub ground: Rgba,
    /// Header and player bar.
    pub bar: Rgba,
    pub sidebar: Rgba,
    /// Cards, the mini player strip.
    pub surface: Rgba,
    /// Menus and popups, a step above the surface.
    pub raised: Rgba,
    /// The panel over the cover in the square mini player.
    pub scrim: Rgba,
    pub hairline: Rgba,
    pub hairline_strong: Rgba,
    /// Inputs, chips, secondary buttons.
    pub field: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub faint: Rgba,
    pub track: Rgba,
    pub accent: Rgba,
    pub on_accent: Rgba,
    /// Accent-coloured text, readable on the background.
    pub accent_text: Rgba,
    /// A light wash of the accent, behind the selected item.
    pub accent_soft: Rgba,
    /// Rows under the mouse.
    pub hover: Rgba,
    /// A selected item in a list (LumiPDF calls it "pressed").
    pub pressed: Rgba,
    /// Background of a segmented control, and its selected segment.
    pub segment: Rgba,
    pub segment_on: Rgba,
    /// Switch off.
    pub switch_off: Rgba,
}

impl Theme {
    /// The theme for `window`, following the user's choice.
    pub fn current(window: &Window, cx: &App) -> Self {
        let value = &crate::settings::settings(cx).read(cx).value;
        let base = match crate::themes::base_of(&value.library_theme) {
            Some(true) => Self::dark(),
            Some(false) => Self::light(),
            None => Self::resolve(value.theme, window.appearance()),
        };
        crate::themes::styled(base, &value.library_theme, &value.accent)
    }

    /// The theme for a player while `light_cover` (a white or pale grey cover) plays: on the
    /// dark theme it turns light, with dark text and the user's accent, as the cover is.
    pub fn for_player(self, light_cover: bool, cx: &App) -> Self {
        if !self.dark || !light_cover {
            return self;
        }
        let value = &crate::settings::settings(cx).read(cx).value;
        crate::themes::styled(Self::light(), "", &value.accent)
    }

    pub fn resolve(mode: ThemeMode, appearance: WindowAppearance) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
            ThemeMode::System => match appearance {
                WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            },
        }
    }

    /// LumiPDF's dark palette (the family's reference), with LumiFi's accent.
    pub fn dark() -> Self {
        Self {
            dark: true,
            ground: rgb(0x161618),
            bar: rgb(0x1c1c1f),
            sidebar: rgb(0x19191b),
            surface: rgb(0x1f1f22),
            raised: rgb(0x26262a),
            scrim: rgba(0x08080abf),
            hairline: rgba(0xffffff14),
            hairline_strong: rgba(0xffffff26),
            field: rgba(0xffffff12),
            text: rgb(0xececea),
            muted: rgb(0x97979a),
            faint: rgb(0x75757a),
            track: rgba(0xffffff1a),
            accent: rgb(ACCENT),
            on_accent: rgb(ON_ACCENT),
            accent_text: rgb(0xff9b80),
            accent_soft: rgba(0xf0613d38),
            hover: rgba(0xffffff12),
            pressed: rgba(0xffffff1c),
            segment: rgba(0xffffff0f),
            segment_on: rgba(0xffffff1f),
            switch_off: rgba(0xffffff2e),
        }
    }

    /// LumiPDF's light palette, with LumiFi's accent.
    pub fn light() -> Self {
        Self {
            dark: false,
            ground: rgb(0xf6f6f4),
            bar: rgb(0xfafaf8),
            sidebar: rgb(0xf1f1ef),
            surface: rgb(0xffffff),
            raised: rgb(0xffffff),
            scrim: rgba(0xfafaf8d9),
            hairline: rgba(0x00000014),
            hairline_strong: rgba(0x00000026),
            field: rgba(0x0000000d),
            text: rgb(0x1d1d1f),
            muted: rgb(0x6e6e73),
            faint: rgb(0x8e8e93),
            track: rgba(0x00000014),
            accent: rgb(ACCENT),
            on_accent: rgb(ON_ACCENT),
            accent_text: rgb(0xc2401f),
            accent_soft: rgba(0xf0613d1c),
            hover: rgba(0x0000000d),
            pressed: rgba(0x00000014),
            segment: rgba(0x0000000d),
            segment_on: rgb(0xffffff),
            switch_off: rgba(0x00000024),
        }
    }
}

static FONTS: std::sync::OnceLock<(gpui::SharedString, gpui::SharedString)> =
    std::sync::OnceLock::new();

/// TeX Gyre Heros: a free (GUST Font License) font drawn after Helvetica. Regular for text,
/// bold for titles.
const HEROS: [&[u8]; 2] = [
    include_bytes!("../assets/fonts/texgyreheros-regular.otf"),
    include_bytes!("../assets/fonts/texgyreheros-bold.otf"),
];

/// The Helvetica family: on macOS the system's Helvetica Neue, elsewhere TeX Gyre Heros. If the
/// system refuses it, the system's own font.
pub fn install_fonts(cx: &mut App) {
    let name = if cfg!(target_os = "macos") {
        "Helvetica Neue"
    } else {
        let fonts = HEROS
            .iter()
            .map(|bytes| std::borrow::Cow::Borrowed(*bytes))
            .collect();
        match cx.text_system().add_fonts(fonts) {
            Ok(()) => "TeX Gyre Heros",
            Err(error) => {
                log::warn!("TeX Gyre Heros not loaded: {error:#}");
                if cfg!(target_os = "windows") {
                    "Arial"
                } else {
                    ".SystemUIFont"
                }
            }
        }
    };
    let _ = FONTS.set((name.into(), name.into()));
}

/// The interface font.
pub fn ui_font(_cx: &App) -> gpui::SharedString {
    text_font()
}

/// The font for page titles.
pub fn display_font(_cx: &App) -> gpui::SharedString {
    title_font()
}

pub fn text_font() -> gpui::SharedString {
    FONTS
        .get()
        .map(|f| f.0.clone())
        .unwrap_or_else(|| ".SystemUIFont".into())
}

pub fn title_font() -> gpui::SharedString {
    FONTS
        .get()
        .map(|f| f.1.clone())
        .unwrap_or_else(|| ".SystemUIFont".into())
}
