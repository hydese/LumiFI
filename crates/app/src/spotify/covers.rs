//! Spotify covers, downloaded once into LumiFi's cache folder and shown from there like the
//! covers of the files on the computer.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use crate::settings::Paths;

fn folder() -> PathBuf {
    Paths::cache_dir().join("spotify-covers")
}

/// The start of Spotify's picture names says what they show and how big, smallest first: the
/// rest is the same for every size. The middle one is for lists and cards.
const SIZES: [[&str; 3]; 3] = [
    // Albums: 64, 300, 640.
    ["ab67616d00004851", "ab67616d00001e02", "ab67616d0000b273"],
    // Artists: 160, 320, 640.
    ["ab6761610000f178", "ab67616100005174", "ab6761610000e5eb"],
    // People: 64, 300 (the biggest there is).
    ["ab67757000003b82", "ab6775700000ee85", "ab6775700000ee85"],
];

/// The same picture at the size wanted: `large` for the big ones (a page's cover, the song
/// playing), otherwise at least 300 points. Other addresses stay as they are.
pub fn sized(url: &str, large: bool) -> String {
    for codes in SIZES {
        for code in codes {
            // Never a smaller one than what was given.
            if url.contains(code) && (large || code == codes[0]) {
                return url.replace(code, if large { codes[2] } else { codes[1] });
            }
        }
    }
    if large {
        return url.replace("mosaic.scdn.co/300/", "mosaic.scdn.co/640/");
    }
    url.replace("mosaic.scdn.co/60/", "mosaic.scdn.co/300/")
}

/// The big picture and `true`, or the normal one meanwhile.
pub fn cover_large(url: &str) -> (Option<PathBuf>, bool) {
    let large = sized(url, true);
    if large == url || gave_up(&large) {
        return (cover_path(url), true);
    }
    match fetch_or_find(&large) {
        Some(file) => (Some(file), true),
        None => (cover_path(url), false),
    }
}

fn gave_up(url: &str) -> bool {
    DOWNLOADS
        .failures
        .lock()
        .is_ok_and(|f| f.get(url).is_some_and(|n| *n >= 3))
}

/// Where the picture at `url` is (or will be) kept.
pub fn file_for(url: &str) -> PathBuf {
    // FNV-1a: short, stable names.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in url.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    folder().join(format!("{hash:016x}.jpg"))
}

struct Downloads {
    asked: Mutex<HashSet<String>>,
    /// Failed downloads, by address: tried again a few times, not forever.
    failures: Mutex<std::collections::HashMap<String, u32>>,
    queue: Mutex<Sender<String>>,
}

static DOWNLOADS: LazyLock<Downloads> = LazyLock::new(|| {
    let (sender, receiver) = channel::<String>();
    let receiver = std::sync::Arc::new(Mutex::new(receiver));
    // Three at a time: a page of covers arrives quickly without flooding the network.
    for n in 0..3 {
        let receiver = receiver.clone();
        let _ = std::thread::Builder::new()
            .name(format!("lumifi-covers-{n}"))
            .spawn(move || {
                let agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(15)))
                    .build()
                    .new_agent();
                loop {
                    let next = receiver.lock().ok().and_then(|r| r.recv().ok());
                    let Some(url) = next else {
                        break;
                    };
                    if download(&agent, &url) {
                        super::changed();
                    } else {
                        failed(&url);
                    }
                }
            });
    }
    Downloads {
        asked: Mutex::new(HashSet::new()),
        failures: Mutex::new(std::collections::HashMap::new()),
        queue: Mutex::new(sender),
    }
});

/// A download failed: it may be asked again (up to three times in all).
fn failed(url: &str) {
    let tries = DOWNLOADS
        .failures
        .lock()
        .map(|mut f| {
            let n = f.entry(url.to_owned()).or_insert(0);
            *n += 1;
            *n
        })
        .unwrap_or(3);
    if tries < 3
        && let Ok(mut asked) = DOWNLOADS.asked.lock()
    {
        asked.remove(url);
    }
}

fn download(agent: &ureq::Agent, url: &str) -> bool {
    let target = file_for(url);
    let mut response = match agent.get(url).call() {
        Ok(response) => response,
        Err(error) => {
            log::info!("spotify cover {url}: {error}");
            return false;
        }
    };
    let Ok(bytes) = response
        .body_mut()
        .with_config()
        .limit(8 << 20)
        .read_to_vec()
    else {
        return false;
    };
    let _ = std::fs::create_dir_all(folder());
    let temp = target.with_extension("part");
    std::fs::write(&temp, bytes).is_ok() && std::fs::rename(&temp, &target).is_ok()
}

/// The cover on disk, or `None` while it downloads (the windows redraw when it arrives).
pub fn cover_path(url: &str) -> Option<PathBuf> {
    let better = sized(url, false);
    if better != url && !gave_up(&better) {
        return fetch_or_find(&better);
    }
    fetch_or_find(url)
}

fn fetch_or_find(url: &str) -> Option<PathBuf> {
    // Asked for every cover on screen at every frame: the disk is looked at once.
    static FOUND: LazyLock<Mutex<std::collections::HashMap<String, PathBuf>>> =
        LazyLock::new(Default::default);
    if let Ok(found) = FOUND.lock()
        && let Some(file) = found.get(url)
    {
        return Some(file.clone());
    }
    let file = file_for(url);
    // Being downloaded: `download` writes it, and then the windows redraw.
    if file.exists() {
        if let Ok(mut found) = FOUND.lock() {
            found.insert(url.to_owned(), file.clone());
        }
        return Some(file);
    }
    let first_time = DOWNLOADS
        .asked
        .lock()
        .is_ok_and(|mut asked| asked.insert(url.to_owned()));
    if first_time && let Ok(queue) = DOWNLOADS.queue.lock() {
        let _ = queue.send(url.to_owned());
    }
    None
}

/// The picture's bytes, downloading it now if needed (for the playing track's artwork).
pub fn bytes_now(url: &str) -> Option<Vec<u8>> {
    let file = file_for(url);
    if let Ok(bytes) = std::fs::read(&file) {
        return Some(bytes);
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .new_agent();
    download(&agent, url).then(|| std::fs::read(&file).ok())?
}

#[cfg(test)]
mod tests {
    use super::sized;

    #[test]
    fn pictures_come_at_the_size_wanted() {
        let of = |code: &str| format!("https://i.scdn.co/image/{code}aabbccddeeff00112233aabb");
        assert_eq!(
            sized(&of("ab67616d00004851"), false),
            of("ab67616d00001e02")
        );
        assert_eq!(
            sized(&of("ab67616d00001e02"), false),
            of("ab67616d00001e02")
        );
        assert_eq!(sized(&of("ab67616d00001e02"), true), of("ab67616d0000b273"));
        assert_eq!(
            sized(&of("ab67616d0000b273"), false),
            of("ab67616d0000b273")
        );
        assert_eq!(
            sized("https://example.com/a.jpg", true),
            "https://example.com/a.jpg"
        );
    }
}
