//! "Novità": what changed in this version, shown once after an update (as in LumiPDF). The
//! entries live in `data/releases.json`, built into the app; the same text becomes the release
//! notes on GitHub.

use gpui::actions;
use serde::Deserialize;

actions!(lumifi, [ShowWhatsNew]);

#[derive(Debug, Clone, Deserialize)]
pub struct Item {
    pub tag: String,
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub version: String,
    pub title: String,
    pub items: Vec<Item>,
}

#[derive(Deserialize)]
struct File {
    releases: Vec<Release>,
}

const RELEASES: &str = include_str!("../data/releases.json");

pub fn all() -> Vec<Release> {
    serde_json::from_str::<File>(RELEASES)
        .map(|f| f.releases)
        .unwrap_or_default()
}

/// The entry for this build's version.
pub fn current() -> Option<Release> {
    all()
        .into_iter()
        .find(|r| r.version == env!("CARGO_PKG_VERSION"))
}

/// The label of a tag, as LumiPDF writes it.
pub fn tag_label(tag: &str) -> &'static str {
    match tag {
        "new" => crate::i18n::t("Nuovo"),
        "better" => crate::i18n::t("Migliorato"),
        _ => crate::i18n::t("Corretto"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_version_has_its_notes() {
        let release = current().expect("add this version to data/releases.json");
        assert!(!release.items.is_empty());
        for item in all().iter().flat_map(|r| &r.items) {
            assert!(matches!(item.tag.as_str(), "new" | "better" | "fixed"));
        }
    }
}
