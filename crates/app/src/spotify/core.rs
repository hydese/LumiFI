//! The connection to Spotify: signing in through the browser, the librespot session that plays
//! the music, and the token for the Web API.
//!
//! Signing in uses the same client id and flow as `librespot --enable-oauth` (Spotify's own
//! desktop client id, PKCE, no secret, redirect to 127.0.0.1:5588): since August 2026 that is the
//! only kind of sign-in Spotify accepts for playback. Each person signs in with their own
//! Premium account; the session keeps reusable credentials in LumiFi's data folder, so the
//! browser is needed only the first time.
//!
//! librespot ends the program for accounts that aren't Premium, so the account type is checked
//! on the Web API before a session is ever opened.

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, anyhow, bail};
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::{Session, SessionConfig};
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Auth {
    access: String,
    refresh: String,
    /// Seconds since 1970.
    expires: u64,
}

struct Core {
    runtime: tokio::runtime::Runtime,
    session: Mutex<Option<Session>>,
    auth: Mutex<Option<Auth>>,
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
    auth: Mutex::new(load_auth()),
    connecting: Mutex::new(()),
});

pub fn runtime() -> &'static tokio::runtime::Runtime {
    &CORE.runtime
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn auth_file() -> PathBuf {
    folder().join("oauth.json")
}

fn load_auth() -> Option<Auth> {
    serde_json::from_slice(&std::fs::read(auth_file()).ok()?).ok()
}

fn store_auth(auth: &Auth) {
    let _ = std::fs::create_dir_all(folder());
    if let Ok(bytes) = serde_json::to_vec(auth) {
        let _ = std::fs::write(auth_file(), bytes);
    }
    if let Ok(mut slot) = CORE.auth.lock() {
        *slot = Some(auth.clone());
    }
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
    auth_file().exists() && folder().join("credentials.json").exists()
}

fn store_token(token: super::oauth::Token) -> Auth {
    let auth = Auth {
        access: token.access,
        refresh: token.refresh,
        expires: now() + token.expires_in,
    };
    store_auth(&auth);
    auth
}

/// The first time: the browser opens on Spotify, the person signs in, LumiFi gets a token and
/// opens the session. Blocks until the browser comes back.
pub fn sign_in() -> anyhow::Result<()> {
    set_phase("Accedi nella pagina di Spotify che si è aperta nel browser, poi torna qui.");
    let token = super::oauth::sign_in(SCOPES)?;
    log::info!("spotify: token received");
    let access = store_token(token).access;
    set_phase("Controllo dell'account…");
    check_premium()?;
    log::info!("spotify: account is Premium");
    set_phase("Collegamento a Spotify…");
    connect(Credentials::with_access_token(access))?;
    log::info!("spotify: connected");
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
    check_premium()?;
    if current().is_some() {
        return Ok(());
    }
    let credentials = Cache::new(Some(folder()), None, None, None)
        .ok()
        .and_then(|c| c.credentials())
        .ok_or_else(|| anyhow!("accedi di nuovo a Spotify"))?;
    connect(credentials)
}

/// Premium was confirmed during this run.
static PREMIUM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// librespot would close LumiFi for an account without Premium: ask the Web API first.
fn check_premium() -> anyhow::Result<()> {
    let me = super::web::me()?;
    PREMIUM.store(
        me.product == "premium",
        std::sync::atomic::Ordering::Relaxed,
    );
    if me.product != "premium" {
        sign_out();
        bail!(
            "Serve Spotify Premium: con un account gratuito Spotify non lascia suonare i brani in altri programmi"
        );
    }
    super::catalog::update(|c| c.user = Some(me.user));
    Ok(())
}

fn current() -> Option<Session> {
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

/// The session that plays, reconnected if Spotify dropped it.
pub fn session() -> anyhow::Result<Session> {
    if let Some(session) = current() {
        return Ok(session);
    }
    // One connection at a time: whoever waited here finds the session the other one opened.
    let _one = CORE.connecting.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(session) = current() {
        return Ok(session);
    }
    if !PREMIUM.load(std::sync::atomic::Ordering::Relaxed) {
        check_premium()?;
    }
    let credentials = Cache::new(Some(folder()), None, None, None)
        .ok()
        .and_then(|c| c.credentials())
        .ok_or_else(|| anyhow!("Spotify non è collegato"))?;
    connect_locked(credentials)?;
    CORE.session
        .lock()
        .ok()
        .and_then(|s| s.clone())
        .ok_or_else(|| anyhow!("Spotify non è collegato"))
}

/// A token for the Web API, refreshed when it is about to expire.
pub fn access_token() -> anyhow::Result<String> {
    let auth = CORE
        .auth
        .lock()
        .ok()
        .and_then(|a| a.clone())
        .ok_or_else(|| anyhow!("Spotify non è collegato"))?;
    if auth.expires > now() + 60 {
        return Ok(auth.access);
    }
    refresh(&auth)
}

/// The Web API refused the token (401): get a new one.
pub fn refresh_now() -> anyhow::Result<String> {
    let auth = CORE
        .auth
        .lock()
        .ok()
        .and_then(|a| a.clone())
        .ok_or_else(|| anyhow!("Spotify non è collegato"))?;
    refresh(&auth)
}

fn refresh(auth: &Auth) -> anyhow::Result<String> {
    let token = super::oauth::refresh(&auth.refresh)
        .context("non riesco a rinnovare l'accesso a Spotify")?;
    Ok(store_token(token).access)
}

/// Forgets the account: session, tokens, saved credentials and the audio on disk.
pub fn sign_out() {
    if let Ok(mut slot) = CORE.session.lock()
        && let Some(session) = slot.take()
    {
        session.shutdown();
    }
    if let Ok(mut auth) = CORE.auth.lock() {
        *auth = None;
    }
    for name in ["oauth.json", "credentials.json", "library.json"] {
        let _ = std::fs::remove_file(folder().join(name));
    }
    let _ = std::fs::remove_dir_all(audio_folder());
}

/// For a quick wait in a loop without holding anything.
pub fn pause(time: Duration) {
    std::thread::sleep(time);
}
