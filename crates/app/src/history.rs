//! What was played, newest first, for the queue's "Cronologia". The last 200 tracks, kept in
//! `history.json` in LumiFi's data folder so they are still there after a restart.

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

const KEEP: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Played {
    pub path: PathBuf,
    /// When it started, in ms since 1970.
    pub at: i64,
}

static HISTORY: LazyLock<Mutex<Vec<Played>>> = LazyLock::new(|| Mutex::new(load()));

fn file() -> PathBuf {
    crate::settings::Paths::data_dir().join("history.json")
}

fn load() -> Vec<Played> {
    std::fs::read(file())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// A track started. The same track again right after itself is not counted twice.
pub fn record(path: &std::path::Path) {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let Ok(mut list) = HISTORY.lock() else {
        return;
    };
    if list.first().is_some_and(|p| p.path == path) {
        return;
    }
    list.insert(
        0,
        Played {
            path: path.to_path_buf(),
            at,
        },
    );
    list.truncate(KEEP);
    let snapshot = list.clone();
    std::thread::spawn(move || {
        if let Ok(text) = serde_json::to_vec(&snapshot) {
            let _ = std::fs::write(file(), text);
        }
    });
}

/// Newest first.
pub fn list() -> Vec<Played> {
    HISTORY.lock().map(|l| l.clone()).unwrap_or_default()
}

/// "adesso", "12 min fa", "ieri", "3 giorni fa".
pub fn ago(at: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let minutes = (now - at).max(0) / 60_000;
    match minutes {
        0 => crate::i18n::t("adesso").into(),
        1..=59 => crate::tr!(
            "{minutes} min fa",
            "{minutes} min ago",
            "há {minutes} min",
            "il y a {minutes} min",
            "vor {minutes} Min.",
            "hace {minutes} min"
        ),
        60..=1439 => crate::tr!(
            "{} h fa",
            "{} h ago",
            "há {} h",
            "il y a {} h",
            "vor {} Std.",
            "hace {} h",
            minutes / 60
        ),
        1440..=2879 => crate::i18n::t("ieri").into(),
        _ => crate::tr!(
            "{} giorni fa",
            "{} days ago",
            "há {} dias",
            "il y a {} jours",
            "vor {} Tagen",
            "hace {} días",
            minutes / 1440
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ago_reads_like_italian() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        assert_eq!(ago(now), "adesso");
        assert_eq!(ago(now - 5 * 60_000), "5 min fa");
        assert_eq!(ago(now - 30 * 3_600_000), "ieri");
        assert_eq!(ago(now - 4 * 86_400_000), "4 giorni fa");
    }
}
