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
    let file = file_for(url);
    if file.exists() {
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
