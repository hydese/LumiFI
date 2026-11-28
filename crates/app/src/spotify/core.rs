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

const CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
const REDIRECT: &str = "http://127.0.0.1:5588/login";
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

/// The page the browser shows once the sign-in is done.
const DONE_PAGE: &str = r#"<!doctype html><html lang="it"><head><meta charset="utf-8"><title>LumiFi</title>
<style>body{font-family:system-ui,sans-serif;background:#111;color:#eee;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}
div{text-align:center}h1{font-size:22px;margin:0 0 8px}p{color:#aaa;margin:0}</style></head>
<body><div><h1>Fatto!</h1><p>Spotify è collegato. Puoi chiudere questa pagina e tornare su LumiFi.</p></div></body></html>"#;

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

fn oauth_client(browser: bool) -> anyhow::Result<librespot_oauth::OAuthClient> {
    let mut builder =
        librespot_oauth::OAuthClientBuilder::new(CLIENT_ID, REDIRECT, SCOPES.to_vec())
            .with_custom_message(DONE_PAGE);
    if browser {
        builder = builder.open_in_browser();
    }
    Ok(builder.build()?)
}

fn from_token(token: librespot_oauth::OAuthToken, old_refresh: Option<&str>) -> Auth {
    let left = token
        .expires_at
        .saturating_duration_since(std::time::Instant::now());
    Auth {
        access: token.access_token,
        refresh: if token.refresh_token.is_empty() {
            old_refresh.unwrap_or_default().to_owned()
        } else {
            token.refresh_token
        },
        expires: now() + left.as_secs(),
    }
}

/// The first time: the browser opens on Spotify, the person signs in, LumiFi gets a token and
/// opens the session. Blocks until the browser comes back.
pub fn sign_in() -> anyhow::Result<()> {
    let token = oauth_client(true)?
        .get_access_token()
        .context("l'accesso a Spotify non è andato a buon fine")?;
    let access = token.access_token.clone();
    store_auth(&from_token(token, None));
    check_premium()?;
    connect(Credentials::with_access_token(access))
}

/// At launch, signed in before: the saved credentials open the session.
pub fn reconnect() -> anyhow::Result<()> {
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
        session.connect(credentials, true).await?;
        Ok::<_, librespot_core::Error>(session)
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
    let token = oauth_client(false)?
        .refresh_token(&auth.refresh)
        .context("non riesco a rinnovare l'accesso a Spotify (sei connesso a internet?)")?;
    let fresh = from_token(token, Some(&auth.refresh));
    store_auth(&fresh);
    Ok(fresh.access)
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
