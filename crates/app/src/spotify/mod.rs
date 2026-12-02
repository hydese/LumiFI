//! Spotify: sign in, the user's library (liked songs, playlists, albums, artists), search, and
//! playback through LumiFi's own engine.
//!
//! - [`core`]: the librespot session and the sign-in (OAuth in the browser, Premium only).
//! - [`web`]: the Web API, for the library, search and the heart.
//! - [`stream`]: opens a track for the engine (Ogg Vorbis 320, decrypted as it streams).
//! - [`catalog`]: what is known about tracks, playlists, albums and artists, saved between
//!   launches so the library shows at once.
//!
//! Spotify tracks travel through LumiFi as paths named `spotify:track:<id>`: the queue, the
//! session, playlists and the engine all keep working with paths.

pub mod catalog;
pub mod core;
pub mod covers;
pub mod home;
pub mod internal;
pub mod oauth;
pub mod playlists;
pub mod stream;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, Global, SharedString, Task};

pub use catalog::catalog;

const TRACK_PREFIX: &str = "spotify:track:";

/// The path a Spotify track goes by inside LumiFi.
pub fn track_path(id: &str) -> PathBuf {
    PathBuf::from(format!("{TRACK_PREFIX}{id}"))
}

/// The Spotify id of a track path, if it is one.
pub fn track_id(path: &Path) -> Option<&str> {
    path.to_str()?.strip_prefix(TRACK_PREFIX)
}

pub fn is_spotify(path: &Path) -> bool {
    track_id(path).is_some()
}

/// Liked songs as paths (for the hearts in track lists).
pub fn liked_paths() -> Vec<PathBuf> {
    catalog()
        .read()
        .map(|c| c.liked_paths())
        .unwrap_or_default()
}

/// Bumped whenever something the windows show changed in the background (a page of the
/// library arrived, a cover was downloaded); the model notifies its observers when it moves.
static CHANGES: AtomicU64 = AtomicU64::new(0);

pub fn changed() {
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Not signed in.
    SignedOut,
    /// The browser is open on Spotify's sign-in page.
    SigningIn,
    /// Signed in before: reconnecting.
    Connecting,
    SignedIn,
    /// Something went wrong: shown in the settings and the sidebar.
    Failed(String),
}

/// What a Spotify search found.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub query: String,
    pub tracks: Vec<String>,
    pub albums: Vec<String>,
    pub artists: Vec<String>,
    pub playlists: Vec<String>,
}

/// The windows' view of Spotify. One per app.
pub struct Spotify {
    pub status: Status,
    /// The library is being fetched.
    pub syncing: bool,
    pub found: Option<Found>,
    /// What went wrong with the last change to a playlist (shown for a few seconds).
    pub notice: Option<String>,
    notice_count: u64,
    searching: Option<String>,
    seen_changes: u64,
    _poll: Task<()>,
    _job: Option<Task<()>>,
    _search: Option<Task<()>>,
    _sync: Option<Task<()>>,
}

pub struct GlobalSpotify(pub Entity<Spotify>);
impl Global for GlobalSpotify {}

pub fn spotify(cx: &App) -> Entity<Spotify> {
    cx.global::<GlobalSpotify>().0.clone()
}

/// How often the library is fetched again while LumiFi is open.
const RESYNC: Duration = Duration::from_secs(20 * 60);

impl Spotify {
    pub fn install(cx: &mut App) -> Entity<Spotify> {
        catalog::load_from_disk();
        lumifi_engine::set_remote_opener(Box::new(stream::Opener));
        let entity = cx.new(|cx| {
            let poll = cx.spawn(async move |this, cx| {
                let mut since_sync = Duration::ZERO;
                let mut since_failure = Duration::ZERO;
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(300))
                        .await;
                    since_sync += Duration::from_millis(300);
                    let Ok(()) = this.update(cx, |this: &mut Spotify, cx| {
                        let now = CHANGES.load(Ordering::Relaxed);
                        if now != this.seen_changes {
                            this.seen_changes = now;
                            cx.notify();
                        }
                        if since_sync >= RESYNC && this.status == Status::SignedIn {
                            since_sync = Duration::ZERO;
                            this.sync(cx);
                        }
                        // Signed in before but the connection failed (offline at launch, say):
                        // try again every minute.
                        if matches!(this.status, Status::Failed(_)) && core::has_saved_login() {
                            since_failure += Duration::from_millis(300);
                            if since_failure >= Duration::from_secs(60) {
                                since_failure = Duration::ZERO;
                                this.reconnect(cx);
                            }
                        } else {
                            since_failure = Duration::ZERO;
                        }
                    }) else {
                        break;
                    };
                }
            });
            let mut this = Spotify {
                status: Status::SignedOut,
                syncing: false,
                found: None,
                notice: None,
                notice_count: 0,
                searching: None,
                seen_changes: 0,
                _poll: poll,
                _job: None,
                _search: None,
                _sync: None,
            };
            if core::has_saved_login() {
                this.reconnect(cx);
            }
            this
        });
        cx.set_global(GlobalSpotify(entity.clone()));
        entity
    }

    pub fn signed_in(&self) -> bool {
        self.status == Status::SignedIn
    }

    /// The name shown in the settings ("Leo").
    pub fn user_name(&self) -> Option<String> {
        catalog().read().ok()?.user.as_ref().map(|u| u.name.clone())
    }

    /// Opens the browser on Spotify's sign-in page and waits for it.
    pub fn sign_in(&mut self, cx: &mut Context<Self>) {
        if matches!(self.status, Status::SigningIn | Status::Connecting) {
            return;
        }
        self.status = Status::SigningIn;
        cx.notify();
        let job = cx.background_spawn(async move { guarded(core::sign_in) });
        self._job = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| this.connected(result, cx));
        }));
    }

    /// Gives up waiting for the browser (the sign-in may still finish there; it is ignored).
    pub fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        if self.status == Status::SigningIn {
            oauth::cancel();
            self._job = None;
            self.status = Status::SignedOut;
            cx.notify();
        }
    }

    fn reconnect(&mut self, cx: &mut Context<Self>) {
        self.status = Status::Connecting;
        cx.notify();
        let job = cx.background_spawn(async move { guarded(core::reconnect) });
        self._job = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| this.connected(result, cx));
        }));
    }

    fn connected(&mut self, result: anyhow::Result<()>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => {
                self.status = Status::SignedIn;
                self.sync(cx);
            }
            Err(error) => {
                log::warn!("spotify: {error:#}");
                self.status = Status::Failed(error.to_string());
            }
        }
        cx.notify();
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        self._job = None;
        self._sync = None;
        core::sign_out();
        catalog::clear();
        self.found = None;
        self.status = Status::SignedOut;
        cx.notify();
    }

    /// Fetches the library again (liked songs, playlists, albums, artists).
    pub fn sync(&mut self, cx: &mut Context<Self>) {
        if self.syncing || self.status != Status::SignedIn {
            return;
        }
        self.syncing = true;
        cx.notify();
        let job = cx.background_spawn(async move {
            let library = internal::sync_library();
            // Home after the library, so its cards find the playlists already there.
            if let Err(error) = home::load() {
                log::warn!("spotify home: {error:#}");
            }
            library
        });
        self._sync = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.syncing = false;
                if let Err(error) = result {
                    log::warn!("spotify library: {error:#}");
                }
                cx.notify();
            });
        }));
    }

    /// Makes sure a playlist's or album's tracks are known (fetched the first time it opens).
    pub fn load_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        let known = catalog()
            .read()
            .ok()
            .and_then(|c| c.playlist(id).map(|p| p.loaded));
        if known != Some(true) && self.signed_in() {
            let id = id.to_owned();
            cx.background_spawn(async move {
                let result = internal::load_playlist(&id);
                if let Err(error) = result {
                    log::warn!("spotify playlist {id}: {error:#}");
                }
            })
            .detach();
        }
    }

    pub fn load_album(&mut self, id: &str, cx: &mut Context<Self>) {
        let needed = catalog()
            .read()
            .ok()
            .and_then(|c| c.album(id).map(|a| a.tracks.is_empty()))
            .unwrap_or(true);
        if needed && self.signed_in() {
            let id = id.to_owned();
            cx.background_spawn(async move {
                if let Err(error) = internal::load_album(&id) {
                    log::warn!("spotify album {id}: {error:#}");
                }
            })
            .detach();
        }
    }

    pub fn load_artist(&mut self, id: &str, cx: &mut Context<Self>) {
        let needed = catalog()
            .read()
            .ok()
            .is_none_or(|c| !c.artist_pages.contains_key(id));
        if needed && self.signed_in() {
            let id = id.to_owned();
            cx.background_spawn(async move {
                if let Err(error) = internal::load_artist(&id) {
                    log::warn!("spotify artist {id}: {error:#}");
                }
            })
            .detach();
        }
    }

    /// Searches Spotify (after a short pause in typing; the newest query wins).
    pub fn search(&mut self, query: &str, cx: &mut Context<Self>) {
        let query = query.trim().to_owned();
        if query.is_empty() || !self.signed_in() {
            self.found = None;
            self.searching = None;
            self._search = None;
            cx.notify();
            return;
        }
        if self.found.as_ref().is_some_and(|f| f.query == query)
            || self.searching.as_deref() == Some(&query)
        {
            return;
        }
        self.searching = Some(query.clone());
        self._search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let q = query.clone();
            let result = cx
                .background_spawn(async move {
                    home::search(&q).or_else(|error| {
                        log::warn!("spotify searchview: {error:#}; provo la ricerca semplice");
                        internal::search(&q)
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.searching.as_deref() != Some(&query) {
                    return;
                }
                this.searching = None;
                match result {
                    Ok(found) => this.found = Some(found),
                    Err(error) => log::warn!("spotify search: {error:#}"),
                }
                cx.notify();
            });
        }));
    }

    pub fn is_liked(id: &str) -> bool {
        catalog().read().is_ok_and(|c| c.liked_set.contains(id))
    }

    /// A change to the Spotify playlists, done in the background; if it fails it says so.
    pub fn change(
        &mut self,
        what: &'static str,
        job: impl FnOnce() -> anyhow::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("errore interno")))
                })
                .await;
            if let Err(error) = result {
                log::warn!("spotify {what}: {error:#}");
                let _ = this.update(cx, |this, cx| {
                    this.notify_user(format!("{what}: {error}"), cx)
                });
            }
        })
        .detach();
    }

    /// Shows a short message for a few seconds.
    pub fn notify_user(&mut self, text: String, cx: &mut Context<Self>) {
        self.notice = Some(text);
        self.notice_count += 1;
        let count = self.notice_count;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(7)).await;
            let _ = this.update(cx, |this, cx| {
                if this.notice_count == count {
                    this.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The heart: adds the track to (or takes it out of) "Brani che ti piacciono" on Spotify.
    pub fn toggle_like(&mut self, id: &str, cx: &mut Context<Self>) {
        let like = !Self::is_liked(id);
        catalog::set_liked(id, like);
        cx.notify();
        let id = id.to_owned();
        cx.background_spawn(async move {
            if let Err(error) = internal::set_liked(&id, like) {
                log::warn!("spotify like: {error:#}");
                // Put it back as Spotify has it.
                catalog::set_liked(&id, !like);
            }
        })
        .detach();
    }
}

/// Runs a Spotify step so that a crash inside it becomes an error on screen (and in the log)
/// instead of a sign-in that waits forever.
fn guarded(step: fn() -> anyhow::Result<()>) -> anyhow::Result<()> {
    match std::panic::catch_unwind(step) {
        Ok(result) => result,
        Err(panic) => {
            let text = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "errore interno".into());
            Err(anyhow::anyhow!("errore interno di LumiFi: {text}"))
        }
    }
}

/// "Artist · Album" text and the rest for a Spotify track, from what is known about it.
pub struct Describe {
    pub title: SharedString,
    pub artist: SharedString,
    pub album: SharedString,
    pub duration: Option<Duration>,
    /// A cover already on disk.
    pub cover: Option<PathBuf>,
}

pub fn describe(path: &Path) -> Option<Describe> {
    let id = track_id(path)?;
    let catalog = catalog().read().ok()?;
    let track = catalog.tracks.get(id)?;
    Some(Describe {
        title: track.title.clone().into(),
        artist: track.artists.join(", ").into(),
        album: track.album.clone().into(),
        duration: (track.duration_ms > 0).then(|| Duration::from_millis(track.duration_ms)),
        cover: track.image.as_deref().and_then(covers::cover_path),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_paths() {
        let path = track_path("4uLU6hMCjMI75M1A2tKUQC");
        assert_eq!(track_id(&path), Some("4uLU6hMCjMI75M1A2tKUQC"));
        assert!(is_spotify(&path));
        assert!(!is_spotify(Path::new("C:/Musica/a.flac")));
    }
}
