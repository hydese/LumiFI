//! The connection to Spotify: signing in through the browser and the librespot session that
//! plays the music and reads the library.
//!
//! Signing in uses the same client id and flow as `librespot --enable-oauth` (Spotify's own
//! desktop client id, PKCE, no secret, redirect to 127.0.0.1:5588): since August 2026 that is the
//! only kind of sign-in Spotify accepts for playback. Each person signs in with their own
//! Premium account; the session keeps reusable credentials in LumiFi's data folder, so the
//! browser is needed only the first time.
//!
//! Everything goes through the session (see `internal`), never the public Web API, whose quota
//! for this client id is used up by everyone sharing it. librespot (patched, see
//! patches/README.md) no longer closes the program for free accounts: the account type is read
//! once connected and anything but Premium is signed out with a message.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use anyhow::anyhow;
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::{Session, SessionConfig};

use crate::settings::Paths;

/// What LumiFi asks to do: play, read and change the library and playlists.
const SCOPES: &[&str] = &[
    "streaming",
    "user-read-private",
    "user-read-email",
    "user-library-read",
    "user-library-modify",
    "user-follow-read",
    "user-follow-modify",
    "playlist-read-private",
    "playlist-read-collaborative",
    "playlist-modify-private",
    "playlist-modify-public",
    "user-read-playback-state",
    "user-modify-playback-state",
    "user-read-currently-playing",
    "user-read-recently-played",
    "user-top-read",
];
/// Audio already heard stays on disk up to this size, so it plays again without the network.
const AUDIO_CACHE: u64 = 2 << 30;

pub fn folder() -> PathBuf {
    Paths::data_dir().join("spotify")
}

fn audio_folder() -> PathBuf {
    Paths::cache_dir().join("spotify-audio")
}

struct Core {
    runtime: tokio::runtime::Runtime,
    session: Mutex<Option<Session>>,
    /// Only one connection attempt at a time.
    connecting: Mutex<()>,
}

static CORE: LazyLock<Core> = LazyLock::new(|| Core {
    runtime: tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("lumifi-spotify")
        .enable_all()
        .build()
        .expect("the Spotify runtime starts"),
    session: Mutex::new(None),
    connecting: Mutex::new(()),
});

/// The account was confirmed Premium during this run.
static PREMIUM: AtomicBool = AtomicBool::new(false);

pub fn runtime() -> &'static tokio::runtime::Runtime {
    &CORE.runtime
}

fn credentials_file() -> PathBuf {
    folder().join("credentials.json")
}

/// The same device for Spotify at every launch (it shows in the account's device list).
fn device_id() -> String {
    let file = folder().join("device_id");
    if let Ok(id) = std::fs::read_to_string(&file)
        && !id.trim().is_empty()
    {
        return id.trim().to_owned();
    }
    let id = format!(
        "{:016x}{:016x}",
        crate::queue::Rng::from_entropy().next_u64(),
        crate::queue::Rng::from_entropy().next_u64()
    );
    let _ = std::fs::create_dir_all(folder());
    let _ = std::fs::write(&file, &id);
    id
}

/// Signed in before (the browser isn't needed).
pub fn has_saved_login() -> bool {
    credentials_file().exists()
}

fn saved_credentials() -> Option<Credentials> {
    Cache::new(Some(folder()), None, None, None)
        .ok()
        .and_then(|c| c.credentials())
}

/// The first time: the browser opens on Spotify, the person signs in, LumiFi gets a token and
/// opens the session with it. Blocks until the browser comes back.
pub fn sign_in() -> anyhow::Result<()> {
    set_phase("Accedi nella pagina di Spotify che si è aperta nel browser, poi torna qui.");
    let token = super::oauth::sign_in(SCOPES)?;
    log::info!("spotify: token received");
    set_phase("Collegamento a Spotify…");
    connect(Credentials::with_access_token(token.access))?;
    log::info!("spotify: connected");
    set_phase("Controllo dell'account…");
    check_account()?;
    Ok(())
}

/// What the sign-in is doing, for the windows.
static PHASE: Mutex<String> = Mutex::new(String::new());

fn set_phase(text: &str) {
    if let Ok(mut phase) = PHASE.lock() {
        *phase = text.to_owned();
    }
    super::changed();
}

pub fn phase() -> String {
    PHASE.lock().map(|p| p.clone()).unwrap_or_default()
}

/// At launch, signed in before: the saved credentials open the session.
pub fn reconnect() -> anyhow::Result<()> {
    log::info!("spotify: reconnecting with the saved sign-in");
    session()?;
    Ok(())
}

/// Reads who is signed in and whether the account is Premium; signs out otherwise.
fn check_account() -> anyhow::Result<()> {
    let session = current().ok_or_else(|| anyhow!("Spotify non è collegato"))?;
    let (user, kind) = super::internal::account(&session);
    log::info!("spotify: account {} ({kind:?})", user.id);
    if let Err(error) = super::internal::require_premium(kind.as_deref()) {
        sign_out();
        return Err(error);
    }
    PREMIUM.store(true, Ordering::Relaxed);
    super::catalog::update(|c| c.user = Some(user));
    Ok(())
}

pub(super) fn current() -> Option<Session> {
    CORE.session
        .lock()
        .ok()
        .and_then(|s| s.clone())
        .filter(|s| !s.is_invalid())
}

fn connect(credentials: Credentials) -> anyhow::Result<()> {
    let _one = CORE.connecting.lock().unwrap_or_else(|e| e.into_inner());
    connect_locked(credentials)
}

fn connect_locked(credentials: Credentials) -> anyhow::Result<()> {
    let session = CORE.runtime.block_on(async move {
        let cache = Cache::new(
            Some(folder()),
            None,
            Some(audio_folder()),
            Some(AUDIO_CACHE),
        )?;
        let config = SessionConfig {
            device_id: device_id(),
            ..SessionConfig::default()
        };
        let session = Session::new(config, Some(cache));
        tokio::time::timeout(Duration::from_secs(40), session.connect(credentials, true))
            .await
            .map_err(|_| anyhow!("Spotify non risponde (collegamento scaduto)"))??;
        Ok::<_, anyhow::Error>(session)
    })?;
    if let Ok(mut slot) = CORE.session.lock()
        && let Some(old) = slot.replace(session)
    {
        old.shutdown();
    }
    Ok(())
}

/// The session that plays and reads, reconnected if Spotify dropped it.
pub fn session() -> anyhow::Result<Session> {
    if let Some(session) = current() {
        return Ok(session);
    }
    {
        // One connection at a time: whoever waited here finds the session the other one opened.
        let _one = CORE.connecting.lock().unwrap_or_else(|e| e.into_inner());
        if current().is_none() {
            let credentials =
                saved_credentials().ok_or_else(|| anyhow!("accedi di nuovo a Spotify"))?;
            connect_locked(credentials)?;
        }
    }
    if !PREMIUM.load(Ordering::Relaxed) {
        check_account()?;
    }
    current().ok_or_else(|| anyhow!("Spotify non è collegato"))
}

/// Forgets the account: session, saved credentials, library and the audio on disk.
pub fn sign_out() {
    if let Ok(mut slot) = CORE.session.lock()
        && let Some(session) = slot.take()
    {
        session.shutdown();
    }
    PREMIUM.store(false, Ordering::Relaxed);
    for name in ["oauth.json", "credentials.json", "library.json"] {
        let _ = std::fs::remove_file(folder().join(name));
    }
    let _ = std::fs::remove_dir_all(audio_folder());
}
