//! The interface in Italian (as written in the code) or in English.
//!
//! Every text on screen goes through [`t`] with its Italian wording; in English it is looked up
//! in `data/en.json`. A text missing there stays in Italian.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

static TABLE: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let pairs: HashMap<String, String> =
        serde_json::from_str(include_str!("../data/en.json")).unwrap_or_default();
    pairs
        .into_iter()
        .map(|(it, en)| -> (&'static str, &'static str) {
            (
                Box::leak(it.into_boxed_str()),
                Box::leak(en.into_boxed_str()),
            )
        })
        .collect()
});

/// The text in the interface's language.
pub fn t(italian: &'static str) -> &'static str {
    if !ENGLISH.load(Ordering::Relaxed) {
        return italian;
    }
    TABLE.get(italian).copied().unwrap_or(italian)
}

/// Whether the interface is in English.
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Applies the "Lingua" setting: "it", "en", or empty for the system's language.
pub fn apply(setting: &str) {
    let english = match setting {
        "en" => true,
        "it" => false,
        _ => system_is_english(),
    };
    ENGLISH.store(english, Ordering::Relaxed);
}

/// Italian computers get Italian; every other language gets English.
fn system_is_english() -> bool {
    sys_locale::get_locale()
        .map(|locale| !locale.to_lowercase().starts_with("it"))
        .unwrap_or(false)
}

/// `format!` in the interface's language: the Italian text, then the English one, then the
/// values both use.
#[macro_export]
macro_rules! tr {
    ($it:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::english() {
            format!($en $(, $arg)*)
        } else {
            format!($it $(, $arg)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_and_every_entry_is_filled() {
        assert!(TABLE.len() > 300);
        for (it, en) in TABLE.iter() {
            assert!(!en.trim().is_empty(), "{it}");
        }
        ENGLISH.store(true, Ordering::Relaxed);
        assert_eq!(t("Impostazioni"), "Settings");
        assert_eq!(t("nessuna traduzione qui"), "nessuna traduzione qui");
        ENGLISH.store(false, Ordering::Relaxed);
        assert_eq!(t("Impostazioni"), "Impostazioni");
    }
}
