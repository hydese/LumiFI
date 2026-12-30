//! Library themes, as in Discord: colour combinations over the tokens the library already draws
//! with (background, bars, surfaces, text, accent). Ready-made themes, the accent picked from the
//! Lumi family's eleven colours, and `.lumitheme` files (JSON) for whoever wants to make one.
//!
//! A theme is checked for contrast: text that would be hard to read is reported, and the colours
//! drawn on the accent and the accent-coloured text are corrected on their own.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

use anyhow::{Context as _, anyhow, bail};
use gpui::{Rgba, rgb, rgba};
use serde::{Deserialize, Serialize};

use crate::theme::Theme;

/// A colour of the family palette (docs/FAMIGLIA-LUMI.md §3.2b).
pub struct FamilyColor {
    pub name: &'static str,
    pub fill: u32,
    pub on: u32,
    pub text_light: u32,
    pub text_dark: u32,
}

pub const FAMILY: [FamilyColor; 11] = [
    FamilyColor {
        name: "Rosso",
        fill: 0xed4a49,
        on: 0x111111,
        text_light: 0xc74b47,
        text_dark: 0xf4928a,
    },
    FamilyColor {
        name: "Rosso-arancio",
        fill: 0xf0613d,
        on: 0x111111,
        text_light: 0xc2401f,
        text_dark: 0xff9b80,
    },
    FamilyColor {
        name: "Arancio",
        fill: 0xf58e02,
        on: 0x111111,
        text_light: 0xad6200,
        text_dark: 0xe79f5c,
    },
    FamilyColor {
        name: "Giallo",
        fill: 0xf1c623,
        on: 0x111111,
        text_light: 0x8d7100,
        text_dark: 0xccae4e,
    },
    FamilyColor {
        name: "Verde",
        fill: 0x1cb657,
        on: 0x111111,
        text_light: 0x00893d,
        text_dark: 0x76c788,
    },
    FamilyColor {
        name: "Turchese",
        fill: 0x00b6af,
        on: 0x111111,
        text_light: 0x00837e,
        text_dark: 0x35c9c2,
    },
    FamilyColor {
        name: "Azzurro",
        fill: 0x16a4e2,
        on: 0x111111,
        text_light: 0x007eb0,
        text_dark: 0x5abdf2,
    },
    FamilyColor {
        name: "Blu",
        fill: 0x3d6bf0,
        on: 0xffffff,
        text_light: 0x2f5bd8,
        text_dark: 0x9db8ff,
    },
    FamilyColor {
        name: "Viola",
        fill: 0x9367e9,
        on: 0x111111,
        text_light: 0x8462cd,
        text_dark: 0xb8a1f5,
    },
    FamilyColor {
        name: "Magenta",
        fill: 0xc759c5,
        on: 0x111111,
        text_light: 0xab52a9,
        text_dark: 0xda95d8,
    },
    FamilyColor {
        name: "Rosa",
        fill: 0xe65598,
        on: 0x111111,
        text_light: 0xbf4a7f,
        text_dark: 0xed90b5,
    },
];

/// A ready-made theme: a base (light or dark) and the colours it changes.
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub dark: bool,
    /// ground, bar, sidebar, surface, raised, text, muted, faint.
    pub colors: [u32; 8],
}

pub const PRESETS: [Preset; 7] = [
    Preset {
        id: "mezzanotte",
        name: "Mezzanotte",
        dark: true,
        colors: [
            0x000000, 0x0b0b0c, 0x070708, 0x121214, 0x1b1b1e, 0xececea, 0x97979a, 0x707075,
        ],
    },
    Preset {
        id: "grafite",
        name: "Grafite",
        dark: true,
        colors: [
            0x24262b, 0x2b2e34, 0x272a2f, 0x2f3239, 0x383c44, 0xe9ebee, 0xa0a4ab, 0x7c8088,
        ],
    },
    Preset {
        id: "oceano",
        name: "Oceano",
        dark: true,
        colors: [
            0x0e1924, 0x13212e, 0x101d2a, 0x172839, 0x1e3247, 0xe4eef7, 0x93aabd, 0x6f879b,
        ],
    },
    Preset {
        id: "foresta",
        name: "Foresta",
        dark: true,
        colors: [
            0x111914, 0x16201a, 0x131c16, 0x1a261f, 0x223028, 0xe6efe8, 0x97ab9e, 0x72887b,
        ],
    },
    Preset {
        id: "vino",
        name: "Vino",
        dark: true,
        colors: [
            0x1b1114, 0x23161a, 0x1f1317, 0x2a1a1f, 0x341f26, 0xf3e7e9, 0xb3999f, 0x8e757b,
        ],
    },
    Preset {
        id: "sabbia",
        name: "Sabbia",
        dark: false,
        colors: [
            0xf3eee4, 0xf8f4ec, 0xede7db, 0xfbf8f2, 0xffffff, 0x2a2520, 0x6f6458, 0x8f8375,
        ],
    },
    Preset {
        id: "nebbia",
        name: "Nebbia",
        dark: false,
        colors: [
            0xeef1f5, 0xf5f7fa, 0xe7ebf0, 0xffffff, 0xffffff, 0x1c2430, 0x5c6878, 0x828d9c,
        ],
    },
];

/// A `.lumitheme` file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeFile {
    pub format: u32,
    pub name: String,
    /// "dark" or "light": the colours not given come from LumiFi's dark or light theme.
    pub base: String,
    /// Token → "#rrggbb" or "#rrggbbaa".
    pub colors: std::collections::BTreeMap<String, String>,
}

/// A theme made in the settings: a base and three colours, from which the others come. It is
/// written whole in the setting: "custom:dark:#101820:#182430:#eeeeee".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Custom {
    pub dark: bool,
    pub ground: Rgba,
    pub surface: Rgba,
    pub text: Rgba,
}

impl Custom {
    /// One to start from: the colours of `theme`.
    pub fn from_theme(theme: &Theme) -> Self {
        let ground = over(theme.ground, rgb(0x000000));
        Self {
            dark: theme.dark,
            ground,
            surface: over(theme.surface, ground),
            text: over(theme.text, ground),
        }
    }

    pub fn read(setting: &str) -> Option<Self> {
        let mut parts = setting.strip_prefix("custom:")?.split(':');
        let dark = parts.next()? == "dark";
        let mut colour = || parse_color(parts.next()?);
        Some(Self {
            dark,
            ground: colour()?,
            surface: colour()?,
            text: colour()?,
        })
    }

    pub fn write(&self) -> String {
        format!(
            "custom:{}:{}:{}:{}",
            if self.dark { "dark" } else { "light" },
            hex(self.ground),
            hex(self.surface),
            hex(self.text)
        )
    }

    fn apply(&self, theme: &mut Theme) {
        theme.ground = self.ground;
        theme.surface = self.surface;
        theme.text = self.text;
        // The bars stand between the background and the cards.
        theme.bar = mix(self.ground, self.surface, 0.5);
        theme.sidebar = mix(self.ground, self.surface, 0.25);
        theme.raised = mix(self.surface, self.text, if self.dark { 0.06 } else { 0. });
        theme.muted = mix(self.ground, self.text, 0.62);
        theme.faint = mix(self.ground, self.text, 0.46);
    }
}

/// Black or white, whichever reads better on this colour.
pub fn ink(on: Rgba) -> Rgba {
    let (black, white) = (rgb(0x111111), rgb(0xffffff));
    if contrast(black, on) >= contrast(white, on) {
        black
    } else {
        white
    }
}

/// The tokens a `.lumitheme` can set.
pub const TOKENS: [&str; 15] = [
    "ground",
    "bar",
    "sidebar",
    "surface",
    "raised",
    "hairline",
    "field",
    "text",
    "muted",
    "faint",
    "track",
    "accent",
    "on_accent",
    "accent_text",
    "hover",
];

/// The themes installed from files, read once and again after an installation.
static INSTALLED: LazyLock<RwLock<Vec<(String, ThemeFile)>>> =
    LazyLock::new(|| RwLock::new(read_installed()));

pub fn folder() -> PathBuf {
    crate::settings::Paths::data_dir().join("themes")
}

fn read_installed() -> Vec<(String, ThemeFile)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(folder()) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lumitheme"))
            && let Ok(file) = read_file(&path)
        {
            let id = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            out.push((id, file));
        }
    }
    out.sort_by_key(|(_, f)| f.name.to_lowercase());
    out
}

pub fn installed() -> Vec<(String, ThemeFile)> {
    INSTALLED.read().map(|t| t.clone()).unwrap_or_default()
}

pub fn parse_color(text: &str) -> Option<Rgba> {
    let hex = text.trim().strip_prefix('#')?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(rgb(value)),
        8 => Some(rgba(value)),
        _ => None,
    }
}

pub fn hex(color: Rgba) -> String {
    let c = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    if color.a >= 0.999 {
        format!("#{:02x}{:02x}{:02x}", c(color.r), c(color.g), c(color.b))
    } else {
        format!(
            "#{:02x}{:02x}{:02x}{:02x}",
            c(color.r),
            c(color.g),
            c(color.b),
            c(color.a)
        )
    }
}

pub fn read_file(path: &Path) -> anyhow::Result<ThemeFile> {
    let text = std::fs::read_to_string(path).context("non riesco a leggere il file")?;
    if text.len() > 64 * 1024 {
        bail!("il file è troppo grande per essere un tema");
    }
    let file: ThemeFile =
        serde_json::from_str(&text).map_err(|e| anyhow!("il file non è un tema valido: {e}"))?;
    if file.name.trim().is_empty() {
        bail!("il tema non ha un nome (\"name\")");
    }
    if file.base != "dark" && file.base != "light" {
        bail!("\"base\" deve essere \"dark\" o \"light\"");
    }
    for (token, value) in &file.colors {
        if !TOKENS.contains(&token.as_str()) {
            bail!(
                "colore sconosciuto \"{token}\" (si possono usare: {})",
                TOKENS.join(", ")
            );
        }
        if parse_color(value).is_none() {
            bail!("\"{token}\": \"{value}\" non è un colore (scrivilo come #rrggbb)");
        }
    }
    Ok(file)
}

/// Copies a `.lumitheme` into LumiFi's themes and returns its id.
pub fn install(path: &Path) -> anyhow::Result<String> {
    let file = read_file(path)?;
    std::fs::create_dir_all(folder())?;
    let id: String = file
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim()
        .to_owned();
    let id = if id.is_empty() { "tema".to_owned() } else { id };
    std::fs::write(
        folder().join(format!("{id}.lumitheme")),
        serde_json::to_string_pretty(&file)?,
    )?;
    if let Ok(mut all) = INSTALLED.write() {
        *all = read_installed();
    }
    Ok(id)
}

pub fn remove(id: &str) {
    let _ = std::fs::remove_file(folder().join(format!("{id}.lumitheme")));
    if let Ok(mut all) = INSTALLED.write() {
        *all = read_installed();
    }
}

/// The theme in use as a `.lumitheme`, to start a new one from.
pub fn export(theme: &Theme, name: &str) -> ThemeFile {
    let mut colors = std::collections::BTreeMap::new();
    for (token, color) in [
        ("ground", theme.ground),
        ("bar", theme.bar),
        ("sidebar", theme.sidebar),
        ("surface", theme.surface),
        ("raised", theme.raised),
        ("hairline", theme.hairline),
        ("field", theme.field),
        ("text", theme.text),
        ("muted", theme.muted),
        ("faint", theme.faint),
        ("track", theme.track),
        ("accent", theme.accent),
        ("on_accent", theme.on_accent),
        ("accent_text", theme.accent_text),
        ("hover", theme.hover),
    ] {
        colors.insert(token.to_owned(), hex(color));
    }
    ThemeFile {
        format: 1,
        name: name.to_owned(),
        base: if theme.dark { "dark" } else { "light" }.to_owned(),
        colors,
    }
}

// Contrast (WCAG 2) ------------------------------------------------------------------------------

/// A colour over another (for the see-through ones).
fn over(top: Rgba, below: Rgba) -> Rgba {
    let a = top.a;
    Rgba {
        r: top.r * a + below.r * (1. - a),
        g: top.g * a + below.g * (1. - a),
        b: top.b * a + below.b * (1. - a),
        a: 1.,
    }
}

fn luminance(c: Rgba) -> f32 {
    let f = |v: f32| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}

pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: 1.,
    }
}

/// Fixes what can be fixed alone: the colour on the accent (black or white, whichever reads
/// better) and the accent-coloured text (moved towards the text colour until it reads).
fn repair(theme: &mut Theme) {
    if contrast(theme.on_accent, theme.accent) < 4.5 {
        theme.on_accent = ink(theme.accent);
    }
    let ground = over(theme.ground, rgb(0x000000));
    let mut t = 0.0;
    while contrast(over(theme.accent_text, ground), ground) < 4.5 && t < 1.0 {
        t += 0.1;
        theme.accent_text = mix(theme.accent, theme.text, t);
    }
}

/// What reads badly in a theme, in words.
pub fn problems(theme: &Theme) -> Vec<String> {
    let ground = over(theme.ground, rgb(0x000000));
    let surface = over(theme.surface, ground);
    let mut out = Vec::new();
    let mut check = |what: &'static str, fg: Rgba, bg: Rgba, min: f32| {
        let ratio = contrast(over(fg, bg), bg);
        if ratio < min {
            let what = crate::i18n::t(what);
            out.push(crate::tr!(
                "{what} si legge poco (contrasto {:.1}:1, ne serve almeno {}:1)",
                "{what} is hard to read (contrast {:.1}:1, needs at least {}:1)",
                "{what} se lê mal (contraste {:.1}:1, é preciso pelo menos {}:1)",
                "{what} se lit mal (contraste {:.1}:1, il faut au moins {}:1)",
                "{what} ist schlecht lesbar (Kontrast {:.1}:1, nötig sind mindestens {}:1)",
                "{what} se lee mal (contraste {:.1}:1, hace falta al menos {}:1)",
                ratio,
                if min.fract() == 0.0 {
                    format!("{min:.0}")
                } else {
                    format!("{min:.1}").replace('.', ",")
                }
            ));
        }
    };
    check("Il testo sullo sfondo", theme.text, ground, 4.5);
    check("Il testo sulle schede", theme.text, surface, 4.5);
    check("Il testo secondario", theme.muted, ground, 3.0);
    out
}

// Applying -------------------------------------------------------------------------------------

fn apply_file(theme: &mut Theme, file: &ThemeFile) {
    for (token, value) in &file.colors {
        let Some(color) = parse_color(value) else {
            continue;
        };
        let slot = match token.as_str() {
            "ground" => &mut theme.ground,
            "bar" => &mut theme.bar,
            "sidebar" => &mut theme.sidebar,
            "surface" => &mut theme.surface,
            "raised" => &mut theme.raised,
            "hairline" => &mut theme.hairline,
            "field" => &mut theme.field,
            "text" => &mut theme.text,
            "muted" => &mut theme.muted,
            "faint" => &mut theme.faint,
            "track" => &mut theme.track,
            "accent" => &mut theme.accent,
            "on_accent" => &mut theme.on_accent,
            "accent_text" => &mut theme.accent_text,
            "hover" => &mut theme.hover,
            _ => continue,
        };
        *slot = color;
    }
    if file.colors.contains_key("hairline") {
        theme.hairline_strong = Rgba {
            a: (theme.hairline.a * 1.8).min(1.),
            ..theme.hairline
        };
    }
    if file.colors.contains_key("accent") {
        let alpha = if theme.dark { 0.22 } else { 0.11 };
        theme.accent_soft = Rgba {
            a: alpha,
            ..theme.accent
        };
    }
}

fn apply_accent(theme: &mut Theme, name: &str) {
    if let Some(color) = FAMILY.iter().find(|c| c.name == name) {
        theme.accent = rgb(color.fill);
        theme.on_accent = rgb(color.on);
        theme.accent_text = rgb(if theme.dark {
            color.text_dark
        } else {
            color.text_light
        });
    } else if let Some(color) = parse_color(name) {
        theme.accent = color;
        theme.on_accent = ink(color);
        // `repair` moves it until it reads.
        theme.accent_text = color;
    } else {
        return;
    }
    theme.accent_soft = Rgba {
        a: if theme.dark { 0.22 } else { 0.11 },
        ..theme.accent
    };
}

/// The base a theme stands on: `Some(dark)` when the theme fixes it, `None` to follow
/// Sistema / Chiaro / Scuro.
pub fn base_of(library_theme: &str) -> Option<bool> {
    if let Some(preset) = PRESETS.iter().find(|p| p.id == library_theme) {
        return Some(preset.dark);
    }
    if let Some(custom) = Custom::read(library_theme) {
        return Some(custom.dark);
    }
    let id = library_theme.strip_prefix("file:")?;
    let all = INSTALLED.read().ok()?;
    let (_, file) = all.iter().find(|(i, _)| i == id)?;
    Some(file.base == "dark")
}

/// The library's colours: the base palette with the chosen theme and accent over it.
pub fn styled(mut theme: Theme, library_theme: &str, accent: &str) -> Theme {
    if let Some(preset) = PRESETS.iter().find(|p| p.id == library_theme) {
        let [ground, bar, sidebar, surface, raised, text, muted, faint] = preset.colors;
        theme.ground = rgb(ground);
        theme.bar = rgb(bar);
        theme.sidebar = rgb(sidebar);
        theme.surface = rgb(surface);
        theme.raised = rgb(raised);
        theme.text = rgb(text);
        theme.muted = rgb(muted);
        theme.faint = rgb(faint);
    } else if let Some(custom) = Custom::read(library_theme) {
        custom.apply(&mut theme);
    } else if let Some(id) = library_theme.strip_prefix("file:")
        && let Ok(all) = INSTALLED.read()
        && let Some((_, file)) = all.iter().find(|(i, _)| i == id)
    {
        apply_file(&mut theme, file);
    }
    if !accent.is_empty() {
        apply_accent(&mut theme, accent);
    }
    repair(&mut theme);
    theme
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast(rgb(0x000000), rgb(0xffffff)) - 21.0).abs() < 0.01);
        assert!((contrast(rgb(0x777777), rgb(0xffffff)) - 4.48).abs() < 0.05);
    }

    #[test]
    fn every_preset_reads_well() {
        for preset in &PRESETS {
            let base = if preset.dark {
                Theme::dark()
            } else {
                Theme::light()
            };
            let theme = styled(base, preset.id, "");
            assert!(
                problems(&theme).is_empty(),
                "{}: {:?}",
                preset.name,
                problems(&theme)
            );
        }
    }

    #[test]
    fn a_custom_theme_is_kept_whole_in_its_setting() {
        for base in [Theme::dark(), Theme::light()] {
            let custom = Custom::from_theme(&base);
            let setting = custom.write();
            assert_eq!(Custom::read(&setting).unwrap().write(), setting);
            assert_eq!(base_of(&setting), Some(base.dark));
            let theme = styled(base, &setting, "#ffff88");
            assert!(problems(&theme).is_empty(), "{:?}", problems(&theme));
            assert_eq!(hex(theme.accent), "#ffff88");
        }
        assert_eq!(Custom::read("custom:dark:#101010"), None);
        assert_eq!(Custom::read("oceano"), None);
    }

    #[test]
    fn a_pale_accent_gets_dark_text_on_it() {
        let mut theme = Theme::dark();
        theme.accent = rgb(0xffff88);
        theme.on_accent = rgb(0xffffff);
        repair(&mut theme);
        assert!(contrast(theme.on_accent, theme.accent) >= 4.5);
    }

    #[test]
    fn theme_files_are_checked() {
        let dir = std::env::temp_dir().join(format!("lumitheme-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.lumitheme");
        std::fs::write(&path, r##"{"format":1,"name":"Prova","base":"dark","colors":{"ground":"#101010","accent":"#00ff00"}}"##).unwrap();
        let file = read_file(&path).unwrap();
        let mut theme = Theme::dark();
        apply_file(&mut theme, &file);
        assert_eq!(hex(theme.ground), "#101010");
        std::fs::write(
            &path,
            r##"{"name":"X","base":"dark","colors":{"sfondo":"#101010"}}"##,
        )
        .unwrap();
        assert!(
            read_file(&path)
                .unwrap_err()
                .to_string()
                .contains("sconosciuto")
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
