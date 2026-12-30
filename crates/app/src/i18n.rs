//! The interface's languages: the same as LumiPDF's. English is the main one.
//!
//! Texts are written in Italian in the code. [`t`] looks the Italian wording up in the
//! language's table (`data/<code>.json`), then in the English one; the texts with values inside
//! carry every language where they are used ([`tr!`](crate::tr)).

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Language {
    English,
    Italian,
    Portuguese,
    French,
    German,
    Spanish,
}

impl Language {
    /// In the order the menus list them.
    pub const ALL: [Self; 6] = [
        Self::English,
        Self::Italian,
        Self::Portuguese,
        Self::French,
        Self::German,
        Self::Spanish,
    ];

    /// As the settings write it.
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Italian => "it",
            Self::Portuguese => "pt-BR",
            Self::French => "fr",
            Self::German => "de",
            Self::Spanish => "es",
        }
    }

    /// Its name, in itself.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Italian => "Italiano",
            Self::Portuguese => "Português",
            Self::French => "Français",
            Self::German => "Deutsch",
            Self::Spanish => "Español",
        }
    }

    fn of(code: &str) -> Option<Self> {
        let base = code.split(['-', '_']).next()?.to_lowercase();
        Self::ALL
            .into_iter()
            .find(|language| language.code().split('-').next() == Some(&base))
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(Language::Italian as u8);

type Table = HashMap<&'static str, &'static str>;

fn read(json: &str) -> Table {
    let pairs: HashMap<String, String> = serde_json::from_str(json).unwrap_or_default();
    pairs
        .into_iter()
        .map(|(it, text)| -> (&'static str, &'static str) {
            (
                Box::leak(it.into_boxed_str()),
                Box::leak(text.into_boxed_str()),
            )
        })
        .collect()
}

/// A language's table; Italian needs none.
fn table(language: Language) -> Option<&'static Table> {
    static EN: LazyLock<Table> = LazyLock::new(|| read(include_str!("../data/en.json")));
    static PT: LazyLock<Table> = LazyLock::new(|| read(include_str!("../data/pt-BR.json")));
    static FR: LazyLock<Table> = LazyLock::new(|| read(include_str!("../data/fr.json")));
    static DE: LazyLock<Table> = LazyLock::new(|| read(include_str!("../data/de.json")));
    static ES: LazyLock<Table> = LazyLock::new(|| read(include_str!("../data/es.json")));
    match language {
        Language::Italian => None,
        Language::English => Some(&EN),
        Language::Portuguese => Some(&PT),
        Language::French => Some(&FR),
        Language::German => Some(&DE),
        Language::Spanish => Some(&ES),
    }
}

/// The text in the interface's language.
pub fn t(italian: &'static str) -> &'static str {
    text_in(current(), italian)
}

fn text_in(language: Language, italian: &'static str) -> &'static str {
    let Some(own) = table(language) else {
        return italian;
    };
    own.get(italian)
        .or_else(|| table(Language::English)?.get(italian))
        .copied()
        .unwrap_or(italian)
}

/// The interface's language.
pub fn current() -> Language {
    Language::ALL
        .into_iter()
        .find(|language| *language as u8 == CURRENT.load(Ordering::Relaxed))
        .unwrap_or(Language::English)
}

/// Applies the "Lingua" setting: a language's code, or empty for the system's language.
pub fn apply(setting: &str) {
    let language = Language::of(setting).unwrap_or_else(system);
    CURRENT.store(language as u8, Ordering::Relaxed);
}

/// The first of the computer's languages LumiFi speaks, in any country's variety; English when
/// it speaks none.
fn system() -> Language {
    sys_locale::get_locales()
        .find_map(|locale| Language::of(&locale))
        .unwrap_or(Language::English)
}

/// `format!` in the interface's language: the text in Italian, English, Portuguese, French,
/// German and Spanish, then the values they all use. The compiler checks that no language
/// leaves a value out.
#[macro_export]
macro_rules! tr {
    ($it:literal, $en:literal, $pt:literal, $fr:literal, $de:literal, $es:literal
     $(, $arg:expr)* $(,)?) => {
        match $crate::i18n::current() {
            $crate::i18n::Language::Italian => format!($it $(, $arg)*),
            $crate::i18n::Language::English => format!($en $(, $arg)*),
            $crate::i18n::Language::Portuguese => format!($pt $(, $arg)*),
            $crate::i18n::Language::French => format!($fr $(, $arg)*),
            $crate::i18n::Language::German => format!($de $(, $arg)*),
            $crate::i18n::Language::Spanish => format!($es $(, $arg)*),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_every_text() {
        let english = table(Language::English).unwrap();
        assert!(english.len() > 300);
        for language in Language::ALL {
            let Some(own) = table(language) else { continue };
            for italian in english.keys() {
                let text = own.get(italian).copied().unwrap_or_default();
                assert!(!text.trim().is_empty(), "{}: {italian}", language.code());
            }
            for italian in own.keys() {
                assert!(
                    english.contains_key(italian),
                    "{}: no longer used: {italian}",
                    language.code()
                );
            }
        }
        assert_eq!(text_in(Language::English, "Impostazioni"), "Settings");
        assert_eq!(text_in(Language::German, "Impostazioni"), "Einstellungen");
        assert_eq!(text_in(Language::Italian, "Impostazioni"), "Impostazioni");
        assert_eq!(
            text_in(Language::French, "nessuna traduzione"),
            "nessuna traduzione"
        );
    }

    #[test]
    fn a_country_gets_its_language() {
        assert_eq!(Language::of("pt-PT"), Some(Language::Portuguese));
        assert_eq!(Language::of("es_MX"), Some(Language::Spanish));
        assert_eq!(Language::of("it-IT"), Some(Language::Italian));
        assert_eq!(Language::of("ja-JP"), None);
        assert_eq!(Language::of(""), None);
    }
}
