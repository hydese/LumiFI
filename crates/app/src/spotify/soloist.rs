//! Spotify Soloist: Spotify's own small player without windows, for the accounts Spotify doesn't
//! let play inside LumiFi (it refuses them the audio keys; see `stream`).
//!
//! LumiFi looks after it: it downloads it from Spotify when the user says so in the guide (the
//! terms don't allow shipping it), starts it hidden, stops it on the way out and downloads it
//! again when its build expires (every 90 days). Soloist shows up as a Spotify Connect device and
//! LumiFi sends it lists of music like to any other (see `connect`). The buttons, the volume and
//! the jam go through its local WebSocket instead: it answers at once, without Spotify's servers
//! in between, and says exactly where the music is.
//!
//! The user brings two things, once: their own API key, from Spotify's page, and the first link,
//! picking the device in the Spotify app. Accounts that play inside LumiFi never get here.
//!
//! Docs: developer.spotify.com/documentation/soloist

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context as _, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio_tungstenite::tungstenite::Message;

use super::{connect, core};
use crate::settings::Paths;

/// Where Spotify gives the key.
pub const KEY_PAGE: &str = "https://developer.spotify.com/dashboard/soloist";

const ARCHIVE: Option<&str> = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
    Some("https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("https://soloist-builds.spotifycdn.com/soloist_release_osx_arm64.tar.gz")
} else {
    None
};
const PROGRAM: &str = if cfg!(windows) {
    "soloist.exe"
} else {
    "soloist"
};
/// Builds stop working 90 days after they were made: a newer one is fetched well before.
const RENEW_AFTER: Duration = Duration::from_secs(60 * 24 * 60 * 60);
const EXPIRED: i32 = 10;

/// What is remembered between launches. The key is the user's secret: never in the log.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Setup {
    key: String,
    /// The device's name in the Spotify apps.
    name: String,
    /// Spotify refuses this account the audio keys.
    refused: bool,
    /// The guide opened by itself once already.
    offered: bool,
    /// It was linked to the account.
    linked: bool,
    /// Whether the account can play inside LumiFi was looked up after signing in.
    checked: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Off,
    /// 0 to 1, `None` while the size isn't known.
    Downloading(Option<f32>),
    Starting,
    /// Running: the user has to pick it in the Spotify app.
    Waiting,
    /// Running and linked to the account.
    Linked,
    Failed(Problem),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Download(String),
    /// Spotify did not accept the key.
    Key,
    /// It doesn't start, or stops at once.
    Stopped,
    /// Spotify has no build newer than the expired one.
    Expired,
}

struct Shared {
    setup: Setup,
    phase: Phase,
    /// Goes up at every start and stop: a supervisor with an older number gives up.
    turn: u64,
    child: Option<Child>,
    /// Commands to its WebSocket, while the line is open.
    line: Option<tokio::sync::mpsc::UnboundedSender<serde_json::Value>>,
    /// What it says it is playing, while the line is open.
    live: Option<Live>,
}

/// What Soloist itself says it is playing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    /// It is the account's active device.
    pub active: bool,
    pub track: Option<String>,
    pub paused: bool,
    /// The position moves: false while paused and while it is still buffering.
    pub moving: bool,
    /// Position at `at_ms` (this computer's clock, ms since 1970).
    pub position_ms: i64,
    pub at_ms: i64,
    pub duration_ms: i64,
    pub shuffle: bool,
    /// 0 to 1.
    pub volume: f32,
}

impl Live {
    /// Takes in one of its messages. True when only a full snapshot tells the rest.
    fn hear(&mut self, message: &serde_json::Value) -> bool {
        let status = |live: &mut Live, status: &serde_json::Value| {
            if let Some(status) = status.as_str() {
                live.paused = !matches!(status, "playing" | "buffering");
            }
        };
        let position = |live: &mut Live, position: &serde_json::Value| {
            if let Some(ms) = position["position_ms"].as_f64() {
                live.position_ms = ms as i64;
                live.at_ms = position["timestamp_ms"].as_f64().unwrap_or(0.) as i64;
                live.moving = position["speed"].as_f64().unwrap_or(0.) > 0.;
            }
        };
        let item = |live: &mut Live, item: &serde_json::Value| {
            live.track = item["uri"]
                .as_str()
                .and_then(|u| u.strip_prefix("spotify:track:"))
                .map(str::to_owned);
            live.duration_ms = item["decorations"]["playback"]["duration_ms"]
                .as_f64()
                .unwrap_or(0.) as i64;
        };
        if let Some(active) = message["is_active"].as_bool() {
            self.active = active;
        }
        if let Some(volume) = message["volume"].as_f64() {
            self.volume = (volume / 100.).clamp(0., 1.) as f32;
        }
        match message["type"].as_str().unwrap_or_default() {
            "playback_state" => {
                status(self, &message["status"]);
                item(self, &message["item"]);
                position(self, &message["position"]);
                self.shuffle = message["options"]["shuffle"].as_bool().unwrap_or(false);
            }
            "position_sync" => position(self, &message["position"]),
            "playback_changed" => status(self, &message["status"]),
            "options_changed" => {
                self.shuffle = message["options"]["shuffle"].as_bool().unwrap_or(false);
            }
            // The new track's position comes with the snapshot.
            "track_changed" | "device_changed" => return true,
            _ => {}
        }
        false
    }
}

static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(|| {
    Mutex::new(Shared {
        setup: std::fs::read(setup_file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default(),
        phase: Phase::Off,
        turn: 0,
        child: None,
        line: None,
        live: None,
    })
});

fn shared() -> MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

fn folder() -> PathBuf {
    Paths::data_dir().join("soloist")
}

fn setup_file() -> PathBuf {
    folder().join("setup.json")
}

fn program_folder() -> PathBuf {
    folder().join("program")
}

/// The device's identity and its link to the account.
fn device_folder() -> PathBuf {
    folder().join("device")
}

fn cache_folder() -> PathBuf {
    Paths::cache_dir().join("soloist-cache")
}

/// Writes a file only this user can read.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(bytes)
}

fn change_setup(change: impl FnOnce(&mut Setup)) {
    let setup = {
        let mut s = shared();
        change(&mut s.setup);
        s.setup.clone()
    };
    if let Ok(bytes) = serde_json::to_vec(&setup)
        && let Err(error) = write_private(&setup_file(), &bytes)
    {
        log::warn!("soloist: cannot save the setup: {error}");
    }
    super::changed();
}

// The app's side -------------------------------------------------------------------------------

/// There is a Soloist for this computer.
pub fn supported() -> bool {
    ARCHIVE.is_some()
}

pub fn phase() -> Phase {
    shared().phase.clone()
}

pub fn has_key() -> bool {
    !shared().setup.key.is_empty()
}

/// Spotify refuses this account the audio keys.
pub fn refused() -> bool {
    shared().setup.refused
}

pub fn note_refused() {
    if !refused() {
        change_setup(|s| s.refused = true);
    }
}

/// After the first sign-in: can this account play inside LumiFi? Asked once, for a track of the
/// library, so the guide comes before the first play that fails. Blocking.
pub fn check_account() {
    {
        let s = shared();
        if s.setup.checked || s.setup.refused {
            return;
        }
    }
    let Some(path) = super::liked_paths().into_iter().next() else {
        return;
    };
    let answer = super::stream::prepare(&path);
    // Any other trouble (the network, a track not sold here) says nothing about the account.
    if answer.is_ok() {
        change_setup(|s| s.checked = true);
    }
}

/// True only the first time: the guide opens by itself once.
pub fn offer_once() -> bool {
    if !supported() || shared().setup.offered {
        return false;
    }
    change_setup(|s| s.offered = true);
    true
}

/// Set up to the end: the music of a refused account goes to Soloist.
pub fn takes_over() -> bool {
    let s = shared();
    supported() && s.setup.refused && s.setup.linked && !s.setup.key.is_empty()
}

/// The name to look for in the Spotify app.
pub fn device_name() -> String {
    let name = shared().setup.name.clone();
    if !name.is_empty() {
        return name;
    }
    let name = match computer_name() {
        Some(computer) => format!("LumiFi Soloist · {computer}"),
        None => "LumiFi Soloist".to_owned(),
    };
    change_setup(|s| s.name = name.clone());
    name
}

/// Two computers at home must not have the same name in the Spotify app.
fn computer_name() -> Option<String> {
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()?
    } else {
        let output = Command::new("hostname").arg("-s").output().ok()?;
        String::from_utf8(output.stdout).ok()?
    };
    let name: String = name.trim().chars().take(24).collect();
    (!name.is_empty()).then_some(name)
}

/// Soloist among the account's devices.
pub fn device() -> Option<connect::Remote> {
    let name = shared().setup.name.clone();
    if name.is_empty() {
        return None;
    }
    connect::devices().into_iter().find(|d| d.name == name)
}

/// What it plays, from its own mouth; `None` while the line to it is closed.
pub fn live() -> Option<Live> {
    shared().live.clone()
}

/// Sends a command straight to it. False when the line is closed (Spotify Connect remains).
pub fn command(name: &str, fields: serde_json::Value) -> bool {
    let mut command = serde_json::json!({ "type": "command", "command": name });
    if let (Some(command), Some(fields)) = (command.as_object_mut(), fields.as_object()) {
        for (k, v) in fields {
            command.insert(k.clone(), v.clone());
        }
    }
    shared()
        .line
        .as_ref()
        .is_some_and(|line| line.send(command).is_ok())
}

/// Shows at once what was just asked of it; its answer follows in a moment.
pub fn expect(change: impl FnOnce(&mut Live)) {
    if let Some(live) = shared().live.as_mut() {
        change(live);
    }
    super::changed();
}

/// The music is on Soloist, that is on this computer.
pub fn is_playing() -> bool {
    device().is_some_and(|mine| {
        connect::in_charge().is_some_and(|(d, now)| d.id == mine.id && !now.paused)
    })
}

/// What was pasted, if it can be a key.
pub fn clean_key(text: &str) -> Option<String> {
    let key = text.trim().trim_matches(['"', '\'', '`']).trim();
    let plausible = (16..=2048).contains(&key.len())
        && key.chars().all(|c| c.is_ascii_graphic())
        && !key.contains("://");
    plausible.then(|| key.to_owned())
}

/// The key from the guide: Soloist starts with it (downloaded first, if it isn't here).
pub fn use_key(key: String) {
    stop();
    change_setup(|s| s.key = key);
    start();
}

/// Links again from the start (another account, a device that doesn't show up).
pub fn link_again() {
    stop();
    let _ = std::fs::remove_dir_all(device_folder());
    change_setup(|s| s.linked = false);
    start();
}

/// Forgets key and link; `program` removes Soloist itself too.
pub fn forget(program: bool) {
    stop();
    change_setup(|s| *s = Setup::default());
    let _ = std::fs::remove_dir_all(device_folder());
    let _ = std::fs::remove_dir_all(cache_folder());
    if program {
        let _ = std::fs::remove_dir_all(folder());
    }
}

/// Starts Soloist unless it is already running.
pub fn start() {
    if !supported() {
        return;
    }
    let turn = {
        let mut s = shared();
        if s.setup.key.is_empty() || !matches!(s.phase, Phase::Off | Phase::Failed(_)) {
            return;
        }
        s.turn += 1;
        s.phase = Phase::Starting;
        s.turn
    };
    super::changed();
    let name = device_name();
    std::thread::spawn(move || {
        if let Err(problem) = supervise(turn, &name) {
            log::warn!("soloist: {problem:?}");
            set_phase(turn, Phase::Failed(problem));
        }
    });
}

/// Stops it (LumiFi closes, or the setup changes).
pub fn stop() {
    let child = {
        let mut s = shared();
        s.turn += 1;
        s.phase = Phase::Off;
        s.line = None;
        s.live = None;
        s.child.take()
    };
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
    super::changed();
}

// The supervisor -------------------------------------------------------------------------------

fn current(turn: u64) -> bool {
    shared().turn == turn
}

/// False when this supervisor is no longer the current one.
fn set_phase(turn: u64, phase: Phase) -> bool {
    {
        let mut s = shared();
        if s.turn != turn {
            return false;
        }
        if s.phase == phase {
            return true;
        }
        s.phase = phase;
    }
    super::changed();
    true
}

/// Keeps Soloist running until it is stopped, or until it clearly can't run.
fn supervise(turn: u64, name: &str) -> Result<(), Problem> {
    let program = program_folder().join(PROGRAM);
    let age = std::fs::metadata(&program)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| SystemTime::now().duration_since(at).ok());
    if !program.exists() {
        fetch(turn)?;
    } else if age.is_some_and(|a| a > RENEW_AFTER)
        && let Err(error) = fetch(turn)
    {
        // Not now, then: the one here still works until it says otherwise.
        log::info!("soloist: no newer build: {error:?}");
    }
    let mut renewed = false;
    let mut quick_ends = 0;
    while set_phase(turn, Phase::Starting) {
        let began = Instant::now();
        let end = run_once(turn, name, &program).map_err(|error| {
            log::warn!("soloist: {error:#}");
            Problem::Stopped
        })?;
        if !current(turn) {
            break;
        }
        match end {
            End::Key => return Err(Problem::Key),
            End::Code(Some(EXPIRED)) if renewed => return Err(Problem::Expired),
            End::Code(Some(EXPIRED)) => {
                renewed = true;
                fetch(turn)?;
            }
            End::Code(code) => {
                log::warn!("soloist: it stopped ({code:?})");
                if began.elapsed() > Duration::from_secs(60) {
                    quick_ends = 0;
                }
                quick_ends += 1;
                if quick_ends >= 3 {
                    return Err(Problem::Stopped);
                }
                std::thread::sleep(Duration::from_secs(2 * quick_ends));
            }
        }
    }
    Ok(())
}

enum End {
    Code(Option<i32>),
    /// It said the key isn't valid.
    Key,
}

/// One life of the process.
fn run_once(turn: u64, name: &str, program: &Path) -> anyhow::Result<End> {
    end_stray();
    std::fs::create_dir_all(device_folder())?;
    std::fs::create_dir_all(cache_folder())?;
    let key = shared().setup.key.clone();
    let port = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    let mut command = Command::new(program);
    command
        .arg("--device-name")
        .arg(name)
        .arg("--api-key")
        .arg(&key)
        .arg("--data-dir")
        .arg(device_folder())
        .arg("--cache-dir")
        .arg(cache_folder())
        .args(["--cache-size", "1000"])
        // This computer only: whoever reaches it can command the music.
        .args(["--ws", &format!("127.0.0.1:{port}")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::platform::without_console(&mut command);
    // Its error names the program, never its arguments.
    let mut child = command.spawn().context("it doesn't start")?;
    crate::platform::end_with_us(&child);
    let (bad_key_tx, bad_key) = std::sync::mpsc::channel();
    if let Some(out) = child.stdout.take() {
        listen(out, key.clone(), bad_key_tx.clone());
    }
    if let Some(err) = child.stderr.take() {
        listen(err, key, bad_key_tx);
    }
    {
        let mut s = shared();
        if s.turn != turn {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(End::Code(None));
        }
        s.child = Some(child);
    }
    let line = core::runtime().spawn(follow(turn, port));
    let end = loop {
        std::thread::sleep(Duration::from_millis(200));
        let mut s = shared();
        if s.turn != turn {
            break End::Code(None);
        }
        let linked = s.phase == Phase::Linked;
        let Some(child) = s.child.as_mut() else {
            break End::Code(None);
        };
        if let Some(status) = child.try_wait()? {
            s.child = None;
            break End::Code(status.code());
        }
        if bad_key.try_recv().is_ok() && !linked {
            let _ = child.kill();
            let _ = child.wait();
            s.child = None;
            break End::Key;
        }
    };
    line.abort();
    // What it said last may be about the key.
    if matches!(end, End::Code(Some(code)) if code != EXPIRED) && bad_key.try_recv().is_ok() {
        return Ok(End::Key);
    }
    Ok(end)
}

/// Its messages go to the log, without the key.
fn listen(from: impl Read + Send + 'static, key: String, bad_key: std::sync::mpsc::Sender<()>) {
    std::thread::spawn(move || {
        let mut from = BufReader::new(from);
        let mut line = Vec::new();
        while from.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            let text = String::from_utf8_lossy(&line).trim().replace(&key, "•••");
            line.clear();
            if text.is_empty() {
                continue;
            }
            log::info!("soloist: {text}");
            if is_about_a_bad_key(&text) {
                let _ = bad_key.send(());
            }
        }
    });
}

fn is_about_a_bad_key(line: &str) -> bool {
    let line = line.to_lowercase();
    (line.contains("api key") || line.contains("api-key") || line.contains("apikey"))
        && [
            "invalid",
            "not valid",
            "reject",
            "denied",
            "revoked",
            "unauthorized",
            "malformed",
        ]
        .iter()
        .any(|w| line.contains(w))
}

#[derive(Deserialize)]
struct Told {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    logged_in: bool,
}

/// The line to Soloist's WebSocket: whether it is linked to the account, what it plays, and the
/// commands to it.
async fn follow(turn: u64, port: u16) {
    let url = format!("ws://127.0.0.1:{port}/");
    while current(turn) {
        if let Ok((mut socket, _)) = tokio_tungstenite::connect_async(url.as_str()).await {
            let ask = r#"{"type":"command","command":"get_auth_state"}"#;
            let _ = socket.send(Message::text(ask)).await;
            let (line, mut commands) = tokio::sync::mpsc::unbounded_channel();
            {
                let mut s = shared();
                if s.turn != turn {
                    return;
                }
                s.line = Some(line);
            }
            loop {
                let message = tokio::select! {
                    message = socket.next() => match message {
                        Some(Ok(message)) => message,
                        _ => break,
                    },
                    command = commands.recv() => {
                        let Some(command) = command else { break };
                        if socket.send(Message::text(command.to_string())).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let Message::Text(text) = message else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
                    continue;
                };
                if value["type"] == "error" {
                    log::info!("soloist: refused a command: {}", value["message"]);
                    continue;
                }
                let (ask_all, news) = {
                    let mut s = shared();
                    if s.turn != turn {
                        return;
                    }
                    let live = s.live.get_or_insert_with(|| Live {
                        paused: true,
                        ..Default::default()
                    });
                    let before = live.clone();
                    let ask_all = live.hear(&value);
                    (ask_all, *live != before)
                };
                if news {
                    super::changed();
                }
                if ask_all {
                    let ask = r#"{"type":"command","command":"get_state"}"#;
                    let _ = socket.send(Message::text(ask)).await;
                }
                let Ok(told) = serde_json::from_value::<Told>(value) else {
                    continue;
                };
                if told.kind != "auth_state" {
                    continue;
                }
                let phase = if told.logged_in {
                    Phase::Linked
                } else {
                    Phase::Waiting
                };
                if !set_phase(turn, phase) {
                    return;
                }
                if told.logged_in && !shared().setup.linked {
                    log::info!("soloist: linked to the account");
                    change_setup(|s| s.linked = true);
                }
            }
            let mut s = shared();
            if s.turn == turn {
                s.line = None;
                s.live = None;
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

/// A Soloist left by a LumiFi that crashed holds the data folder: it goes first. (On Windows it
/// always ends with LumiFi.)
fn end_stray() {
    #[cfg(unix)]
    {
        let file = device_folder().join("soloist.pid");
        let Some(pid) = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| t.trim().parse::<u32>().ok())
            .filter(|pid| *pid > 1)
        else {
            return;
        };
        let pid = pid.to_string();
        // The number may be another program's by now.
        let is_soloist = Command::new("ps")
            .args(["-p", &pid, "-o", "comm="])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim().ends_with(PROGRAM));
        if is_soloist {
            let _ = Command::new("kill").arg(&pid).status();
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

// The download ---------------------------------------------------------------------------------

fn fetch(turn: u64) -> Result<(), Problem> {
    set_phase(turn, Phase::Downloading(None));
    download(turn).map_err(|error| {
        log::warn!("soloist: download: {error:#}");
        Problem::Download(error.to_string())
    })
}

/// From Spotify's own server into the program folder, replacing what was there.
fn download(turn: u64) -> anyhow::Result<()> {
    let url = ARCHIVE.ok_or_else(|| anyhow!("Soloist non esiste per questo computer"))?;
    log::info!("soloist: downloading {url}");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(600)))
        .https_only(true)
        .build()
        .new_agent();
    let mut response = agent.get(url).call()?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let mut reader = response.body_mut().with_config().limit(300 << 20).reader();
    let mut bytes = Vec::with_capacity(total.unwrap_or(0).min(300 << 20) as usize);
    let mut buffer = vec![0u8; 64 << 10];
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..n]);
        let fraction = total.map(|t| (bytes.len() as f32 / t.max(1) as f32).min(1.0));
        // Whole percents: the windows redraw at each change.
        let fraction = fraction.map(|f| (f * 100.0).floor() / 100.0);
        if !set_phase(turn, Phase::Downloading(fraction)) {
            bail!("annullato");
        }
    }
    let new = folder().join("program-new");
    let _ = std::fs::remove_dir_all(&new);
    std::fs::create_dir_all(&new)?;
    unpack(&bytes, &new)?;
    // The program may sit in a folder of the archive: what counts is the folder it is in.
    let inside = find_program(&new).ok_or_else(|| anyhow!("nell'archivio non c'è Soloist"))?;
    let home = program_folder();
    if home.exists() {
        std::fs::remove_dir_all(&home)?;
    }
    std::fs::rename(inside, &home)?;
    let _ = std::fs::remove_dir_all(&new);
    // Its age counts from now (archives keep the dates of their files).
    if let Ok(file) = std::fs::OpenOptions::new()
        .append(true)
        .open(home.join(PROGRAM))
    {
        let _ = file.set_modified(SystemTime::now());
    }
    Ok(())
}

fn find_program(folder: &Path) -> Option<PathBuf> {
    if folder.join(PROGRAM).is_file() {
        return Some(folder.to_path_buf());
    }
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .find_map(|e| find_program(&e.path()))
}

fn unpack(bytes: &[u8], into: &Path) -> anyhow::Result<()> {
    if bytes.starts_with(b"PK") {
        zip::ZipArchive::new(std::io::Cursor::new(bytes))?.extract(into)?;
        return Ok(());
    }
    let archive = into.join("soloist.tar.gz");
    std::fs::write(&archive, bytes)?;
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(into)
        .status()?;
    let _ = std::fs::remove_file(&archive);
    if !status.success() {
        bail!("l'archivio non si apre");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let key = "abcDEF0123456789_-abc.def";
        assert_eq!(clean_key(&format!("  \"{key}\"\n")).as_deref(), Some(key));
        assert_eq!(clean_key(KEY_PAGE), None);
        assert_eq!(clean_key("ciao"), None);
        assert_eq!(clean_key("una frase copiata per sbaglio"), None);
    }

    #[test]
    fn bad_key_messages() {
        assert!(is_about_a_bad_key("error: Invalid API key"));
        assert!(!is_about_a_bad_key("starting with an API key"));
        assert!(!is_about_a_bad_key("invalid build timestamp"));
    }

    #[test]
    fn unpacks_a_program_in_a_folder() {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(format!("soloist-1/{PROGRAM}"), options)
            .unwrap();
        zip.write_all(b"x").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let into = std::env::temp_dir().join(format!("lumifi-soloist-{}", std::process::id()));
        std::fs::create_dir_all(&into).unwrap();
        unpack(&bytes, &into).unwrap();
        assert_eq!(find_program(&into), Some(into.join("soloist-1")));
        std::fs::remove_dir_all(&into).unwrap();
    }
}
