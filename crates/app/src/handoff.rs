//! One LumiFi at a time. Files and `lumifi://` links opened from outside, and LumiFi opened
//! again: the system starts a new LumiFi each time; when another is already running, the new one
//! leaves what it was given in a file (or just asks to be shown) and ends, and the running one
//! picks it up and comes forward.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use gpui::App;

use crate::settings::Paths;

/// What a second LumiFi opened with nothing to open leaves: "show yourself".
const SHOW: &str = "lumifi://show";

/// Links that arrived in this LumiFi (on the Mac, or at launch) and are still to open.
static WAITING: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn inbox() -> PathBuf {
    Paths::data_dir().join("open.txt")
}

/// The mark of the LumiFi that is running: held for as long as the file stays open.
fn hold() -> Option<File> {
    let _ = std::fs::create_dir_all(Paths::data_dir());
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(Paths::data_dir().join("running.lock"))
        .ok()?;
    file.try_lock().ok()?;
    Some(file)
}

pub fn is_link(text: &str) -> bool {
    text.get(..9)
        .is_some_and(|start| start.eq_ignore_ascii_case("lumifi://"))
}

/// The jam's code in `lumifi://jam/CODE` (browsers may add a slash at the end).
fn jam_code(link: &str) -> Option<String> {
    let rest = link.get(9..)?.trim_end_matches('/');
    let (what, code) = rest.split_once('/')?;
    what.eq_ignore_ascii_case("jam")
        .then(|| crate::jam::parse_code(code))?
}

/// At launch, with what the system asked to open: true when a LumiFi already running takes care
/// of it and this one has nothing to do.
pub fn give(args: &[String]) -> bool {
    if let Some(file) = hold() {
        // Until LumiFi ends.
        std::mem::forget(file);
        return false;
    }
    // Another LumiFi runs: this one only hands over and ends.
    crate::platform::allow_others_forward();
    if args.is_empty() {
        return OpenOptions::new()
            .create(true)
            .append(true)
            .open(inbox())
            .and_then(|mut f| f.write_all(format!("{SHOW}\n").as_bytes()))
            .is_ok();
    }
    let here = std::env::current_dir().unwrap_or_default();
    let lines: String = args
        .iter()
        .map(|a| {
            if is_link(a) {
                format!("{a}\n")
            } else {
                format!("{}\n", here.join(a).display())
            }
        })
        .collect();
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(inbox())
        .and_then(|mut f| f.write_all(lines.as_bytes()))
        .is_ok()
}

/// Links that arrived in this LumiFi: opened as soon as it is ready.
pub fn open(links: Vec<String>) {
    if let Ok(mut waiting) = WAITING.lock() {
        waiting.extend(links);
    }
}

/// Starts looking for what other copies leave.
pub fn install(cx: &mut App) {
    let _ = std::fs::remove_file(inbox());
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let mut items = WAITING
                .lock()
                .map(|mut w| std::mem::take(&mut *w))
                .unwrap_or_default();
            if let Ok(text) = std::fs::read_to_string(inbox()) {
                let _ = std::fs::remove_file(inbox());
                items.extend(text.lines().map(str::to_owned));
            }
            if !items.is_empty() && cx.update(|cx| take(items, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
}

fn take(items: Vec<String>, cx: &mut App) {
    // Opened again (with or without something to open): the window comes forward.
    crate::windows::bring_forward(cx);
    let items: Vec<String> = items
        .into_iter()
        .filter(|i| !i.eq_ignore_ascii_case(SHOW))
        .collect();
    let (links, files): (Vec<String>, Vec<String>) = items.into_iter().partition(|i| is_link(i));
    let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
    if !files.is_empty() && !crate::skin::take_dropped(&files, cx) {
        crate::playback::queue_opened_paths(files);
    }
    if let Some(code) = links.iter().rev().find_map(|l| jam_code(l)) {
        log::info!("jam: opened from a link");
        crate::windows::show_jam(cx);
        if let Some(jam) = crate::jam::jam(cx) {
            jam.update(cx, |jam, cx| jam.join_link(&code, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_jam_links() {
        assert_eq!(jam_code("lumifi://jam/ABC234").as_deref(), Some("ABC234"));
        assert_eq!(jam_code("LumiFi://Jam/abc234/").as_deref(), Some("ABC234"));
        assert_eq!(jam_code("lumifi://jam/"), None);
        assert_eq!(jam_code("lumifi://other/ABC234"), None);
        assert!(is_link("lumifi://jam/ABC234"));
        assert!(!is_link("C:\\Musica\\a.flac"));
        assert!(!is_link("è"));
    }
}
