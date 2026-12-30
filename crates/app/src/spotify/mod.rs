//! Spotify: sign in, the user's library (liked songs, playlists, albums, artists), search, and
//! playback through LumiFi's own engine.
//!
//! - [`core`]: the librespot session and the sign-in (OAuth in the browser, Premium only).
//! - [`web`]: the Web API, for the library, search and the heart.
//! - [`soloist`]: Spotify's own player, for accounts that can't play in the engine.
//! - [`stream`]: opens a track for the engine (Ogg Vorbis 320, decrypted as it streams).
//! - [`catalog`]: what is known about tracks, playlists, albums and artists, saved between
//!   launches so the library shows at once.
//!
//! Spotify tracks travel through LumiFi as paths named `spotify:track:<id>`: the queue, the
//! session, playlists and the engine all keep working with paths.

pub mod catalog;
pub mod connect;
pub mod core;
pub mod covers;
pub mod home;
pub mod internal;
pub mod oauth;
pub mod playlists;
pub mod soloist;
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

/// LumiFi is playing this Spotify playlist: it goes to the top of the "recent" order.
pub fn note_played(id: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    catalog::update(|c| {
        c.played.insert(id.to_owned(), now);
    });
}

/// Fetches what a track is (title, artists, cover) if it isn't known yet: for a track another
/// device plays.
pub fn ensure_track_known(id: &str) {
    static ASKED: std::sync::Mutex<Option<std::collections::HashSet<String>>> =
        std::sync::Mutex::new(None);
    if catalog().read().is_ok_and(|c| c.tracks.contains_key(id)) {
        return;
    }
    {
        let Ok(mut asked) = ASKED.lock() else {
            return;
        };
        if !asked
            .get_or_insert_with(Default::default)
            .insert(id.to_owned())
        {
            return;
        }
    }
    let id = id.to_owned();
    std::thread::spawn(move || {
        let Ok(session) = core::session() else {
            return;
        };
        if let Err(error) = internal::run(internal::learn_tracks(&session, &[id])) {
            log::warn!("spotify track: {error:#}");
        }
        changed();
    });
}

/// A message from the Spotify runtime for the screen (shown by the next poll).
static PENDING_NOTICE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(crate) fn connect_failed(text: String) {
    if let Ok(mut slot) = PENDING_NOTICE.lock() {
        *slot = Some(text);
    }
    changed();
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

/// The guide to Soloist, step by step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideStep {
    /// Why it is needed, what it takes.
    Why,
    /// The key from Spotify's page.
    Key,
    /// Download, start, and the device to pick in the Spotify app.
    Link,
    Done,
}

/// What a Spotify search found.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub query: String,
    pub tracks: Vec<String>,
    pub albums: Vec<String>,
    pub artists: Vec<String>,
    pub playlists: Vec<String>,
    /// Other users' profiles.
    pub people: Vec<catalog::Person>,
}

/// The windows' view of Spotify. One per app.
pub struct Spotify {
    pub status: Status,
    /// The library is being fetched.
    pub syncing: bool,
    pub found: Option<Found>,
    /// What went wrong with the last change to a playlist (shown for a few seconds).
    pub notice: Option<String>,
    /// The notice has a button that opens the guide to Soloist.
    pub notice_guide: bool,
    notice_count: u64,
    /// The guide to Soloist is open, at this step.
    pub guide: Option<GuideStep>,
    /// Waiting for Soloist to start, to give it the music.
    _handover: Option<Task<()>>,
    /// The last searches' answers.
    search_cache: Vec<Found>,
    /// What was last told to Spotify Connect, and when.
    connect_sent: Option<(connect::Mine, std::time::Instant)>,
    /// LumiFi has played Spotify since it started (or was told to): it is a playing device.
    connect_claimed: bool,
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
                        if this.status == Status::SignedIn {
                            this.connect_tick(cx);
                        }
                        // Linked, and among the account's devices: the guide is over.
                        if this.guide == Some(GuideStep::Link)
                            && soloist::phase() == soloist::Phase::Linked
                            && soloist::device().is_some()
                        {
                            this.set_guide(Some(GuideStep::Done), cx);
                        }
                        if let Some(text) = PENDING_NOTICE.lock().ok().and_then(|mut n| n.take()) {
                            this.notify_user(text, cx);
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
                notice_guide: false,
                notice_count: 0,
                guide: None,
                _handover: None,
                connect_sent: None,
                search_cache: Vec::new(),
                connect_claimed: false,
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
                if soloist::takes_over() {
                    soloist::start();
                }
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
        self._handover = None;
        core::sign_out();
        // Both are about the account that leaves.
        soloist::forget(false);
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
            soloist::check_account();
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
                // Found out just now: the guide opens by itself (the welcome has its own button).
                let welcomed = crate::settings::settings(cx).read(cx).value.welcome_done;
                if welcomed && soloist::refused() && !soloist::has_key() && soloist::offer_once() {
                    this.open_guide(cx);
                }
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
            // Unknown, empty, or known only by its list (an artist's page lists its albums
            // without each track's details): load it.
            .and_then(|c| {
                c.album(id).map(|a| {
                    a.tracks.is_empty()
                        || a.tracks.iter().any(|t| !c.tracks.contains_key(t))
                        || a.artist_ids.len() != a.artists.len()
                })
            })
            .unwrap_or(true);
        // Once per album while LumiFi runs: a track Spotify does not describe is not asked for
        // again at every redraw.
        static ASKED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
            std::sync::LazyLock::new(Default::default);
        if !needed || !self.signed_in() {
            return;
        }
        if ASKED
            .lock()
            .is_ok_and(|mut asked| asked.insert(id.to_owned()))
        {
            let id = id.to_owned();
            cx.background_spawn(async move {
                if let Err(error) = internal::load_album(&id) {
                    log::warn!("spotify album {id}: {error:#}");
                    // Failed (the network?): it may be asked again.
                    if let Ok(mut asked) = ASKED.lock() {
                        asked.remove(&id);
                    }
                }
            })
            .detach();
        }
    }

    /// A user's profile for their page, asked once while LumiFi runs (again after a failure).
    pub fn load_user(&mut self, username: &str, cx: &mut Context<Self>) {
        static ASKED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
            std::sync::LazyLock::new(Default::default);
        if !self.signed_in() {
            return;
        }
        if ASKED
            .lock()
            .is_ok_and(|mut asked| asked.insert(username.to_owned()))
        {
            let username = username.to_owned();
            cx.background_spawn(async move {
                if let Err(error) = home::load_user(&username) {
                    log::warn!("spotify user {username}: {error:#}");
                    if let Ok(mut asked) = ASKED.lock() {
                        asked.remove(&username);
                    }
                }
            })
            .detach();
        }
    }

    /// Who follows a user, or whom they follow, asked once while LumiFi runs.
    pub fn load_people(&mut self, username: &str, following: bool, cx: &mut Context<Self>) {
        static ASKED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
            std::sync::LazyLock::new(Default::default);
        let key = format!("{username}/{following}");
        if !self.signed_in() || !ASKED.lock().is_ok_and(|mut a| a.insert(key.clone())) {
            return;
        }
        let username = username.to_owned();
        cx.background_spawn(async move {
            if let Err(error) = home::load_people(&username, following) {
                log::warn!("spotify people {key}: {error:#}");
                if let Ok(mut asked) = ASKED.lock() {
                    asked.remove(&key);
                }
            }
        })
        .detach();
    }

    /// Follows a user or stops: shown at once, then the profile is fetched again to be sure.
    pub fn set_following(&mut self, username: &str, follow: bool, cx: &mut Context<Self>) {
        if !self.signed_in() {
            return;
        }
        catalog::update(|c| {
            if let Some(page) = c.user_pages.get_mut(username) {
                page.followed = Some(follow);
                page.followers = if follow {
                    page.followers + 1
                } else {
                    page.followers.saturating_sub(1)
                };
            }
        });
        cx.notify();
        let username = username.to_owned();
        let task = cx.background_spawn(async move {
            let done = home::set_following(&username, follow);
            if let Err(error) = &done {
                log::warn!("spotify follow {username}: {error:#}");
            }
            // What Spotify says now, right or wrong.
            if let Err(error) = home::load_user(&username) {
                log::warn!("spotify user {username}: {error:#}");
            }
            if let Some(me) = catalog::catalog()
                .read()
                .ok()
                .and_then(|c| c.user.as_ref().map(|u| u.id.clone()))
            {
                let _ = home::load_people(&me, true);
            }
        });
        cx.spawn(async move |this, cx| {
            task.await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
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
        // Asked a moment ago (typing, then deleting): the answer is still here.
        if let Some(found) = self.search_cache.iter().find(|f| f.query == query).cloned() {
            self.found = Some(found);
            self.searching = None;
            self._search = None;
            cx.notify();
            return;
        }
        self.searching = Some(query.clone());
        self._search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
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
                    Ok(found) => {
                        this.search_cache.push(found.clone());
                        if this.search_cache.len() > 30 {
                            this.search_cache.remove(0);
                        }
                        this.found = Some(found)
                    }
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
        self.notify_user_for(text, 7, cx);
    }

    pub fn notify_user_for(&mut self, text: String, seconds: u64, cx: &mut Context<Self>) {
        self.notice = Some(text);
        self.notice_guide = false;
        self.notice_count += 1;
        let count = self.notice_count;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(seconds))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.notice_count == count {
                    this.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Spotify Connect, every poll: starts the device, does what the other devices asked, and
    /// tells them what LumiFi is playing.
    fn connect_tick(&mut self, cx: &mut Context<Self>) {
        connect::ensure_running();
        let playback = crate::playback::playback(cx);
        for event in connect::take_events() {
            log::info!("spotify connect: {event:?}");
            if matches!(event, connect::Event::Play { .. }) {
                // LumiFi is the device with the music from now, while it still opens the track.
                self.connect_claimed = true;
            }
            playback.update(cx, |p, cx| {
                p.act_here(|p| match event {
                    connect::Event::Play {
                        paths,
                        start,
                        position_ms,
                        paused,
                        shuffle,
                    } => {
                        if let Some(on) = shuffle
                            && p.is_shuffled() != on
                        {
                            p.toggle_shuffle(cx);
                        }
                        p.play_list_from(
                            paths,
                            start,
                            Duration::from_millis(u64::from(position_ms)),
                            !paused,
                            cx,
                        );
                    }
                    connect::Event::Pause => {
                        if !p.is_paused() && p.current_path().is_some_and(is_spotify) {
                            p.toggle_play(cx)
                        }
                    }
                    connect::Event::Resume => {
                        if p.is_paused() {
                            p.toggle_play(cx)
                        }
                    }
                    connect::Event::Next => p.next(cx),
                    connect::Event::Previous => p.previous(cx),
                    connect::Event::Seek(ms) => p.seek_to(Duration::from_millis(u64::from(ms)), cx),
                    connect::Event::Shuffle(on) => {
                        if p.is_shuffled() != on {
                            p.toggle_shuffle(cx)
                        }
                    }
                    connect::Event::Repeat { context, track } => {
                        let wanted = if track {
                            crate::queue::Repeat::One
                        } else if context {
                            crate::queue::Repeat::All
                        } else {
                            crate::queue::Repeat::Off
                        };
                        for _ in 0..3 {
                            if p.repeat() == wanted {
                                break;
                            }
                            p.cycle_repeat(cx);
                        }
                    }
                    connect::Event::Queue(path) => p.add_to_queue(vec![path], cx),
                    connect::Event::Volume(v) => p.set_volume(v, cx),
                    connect::Event::TookOver => {
                        self.connect_claimed = false;
                        if !p.is_paused() && p.current_path().is_some_and(is_spotify) {
                            p.toggle_play(cx);
                        }
                    }
                })
            });
        }
        // What LumiFi plays now.
        let mine = {
            let p = playback.read(cx);
            let track = p.current_path().and_then(track_id).map(str::to_owned);
            // LumiFi says it is the device playing only once it has played: a track left
            // paused from last time must not stop the phone.
            if track.is_some() && !p.is_paused() && !p.is_loading() {
                self.connect_claimed = true;
            }
            if p.is_paused() && connect::in_charge().is_some() {
                self.connect_claimed = false;
            }
            let active = track.is_some() && self.connect_claimed;
            let (upcoming, position) = p.upcoming();
            connect::Mine {
                active,
                next: upcoming
                    .iter()
                    .skip(position + 1)
                    .filter_map(|u| track_id(u).map(str::to_owned))
                    .take(20)
                    .collect(),
                paused: p.is_paused() || p.is_loading(),
                position_ms: p.position().as_millis() as i64,
                duration_ms: p
                    .now()
                    .and_then(|n| n.duration)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0),
                shuffle: p.is_shuffled(),
                repeat_context: p.repeat() == crate::queue::Repeat::All,
                repeat_track: p.repeat() == crate::queue::Repeat::One,
                volume: p.volume(),
                track,
            }
        };
        let changed = match &self.connect_sent {
            None => true,
            Some((last, at)) => {
                let expected = if last.paused {
                    last.position_ms
                } else {
                    last.position_ms + at.elapsed().as_millis() as i64
                };
                last.active != mine.active
                    || last.track != mine.track
                    || last.paused != mine.paused
                    || last.shuffle != mine.shuffle
                    || last.repeat_context != mine.repeat_context
                    || last.repeat_track != mine.repeat_track
                    || (last.volume - mine.volume).abs() > 0.01
                    || last.next.first() != mine.next.first()
                    || (mine.active && (expected - mine.position_ms).abs() > 2500)
            }
        };
        if changed && connect::online() {
            self.connect_sent = Some((mine.clone(), std::time::Instant::now()));
            connect::publish(mine);
        }
        // The windows follow the device LumiFi's buttons control, its clock included.
        playback.update(cx, |p, cx| p.follow_elsewhere(cx));
    }

    /// Spotify doesn't let this account play inside LumiFi: the music goes to Soloist, if it is
    /// set up, or to the Spotify app (on this computer or the phone), and LumiFi controls it.
    pub fn play_elsewhere(&mut self, position: Duration, cx: &mut Context<Self>) {
        self.connect_claimed = false;
        if !soloist::takes_over() {
            self.play_through_app(position, cx);
            return;
        }
        if let Some(device) = soloist::device() {
            self.send_queue_to(&device, position, cx);
            return;
        }
        // Still starting (LumiFi was just opened): wait for it.
        soloist::start();
        self._handover = Some(cx.spawn(async move |this, cx| {
            for _ in 0..100 {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                if let Some(device) = soloist::device() {
                    let _ = this.update(cx, |this, cx| this.send_queue_to(&device, position, cx));
                    return;
                }
                if matches!(soloist::phase(), soloist::Phase::Failed(_)) {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.notify_user_for(
                    crate::i18n::t(
                        "Soloist, il lettore di Spotify che suona per LumiFi, non risponde.",
                    )
                    .into(),
                    20,
                    cx,
                );
                this.notice_guide = true;
            });
        }));
    }

    /// LumiFi's queue goes on there, from the current track. False when it has no Spotify track.
    fn send_queue_to(
        &mut self,
        device: &connect::Remote,
        position: Duration,
        cx: &mut Context<Self>,
    ) -> bool {
        let playback = crate::playback::playback(cx);
        let (list, current) = playback.read(cx).upcoming();
        if !list.get(current).is_some_and(|p| is_spotify(p)) {
            return false;
        }
        let start = list[..current].iter().filter(|p| is_spotify(p)).count();
        let ids: Vec<String> = list
            .iter()
            .filter_map(|p| track_id(p).map(str::to_owned))
            .collect();
        let sent = connect::remote_play(&device.id, &ids, start, position.as_millis() as u64);
        if let Err(error) = sent {
            self.notify_user(format!("Spotify Connect: {error}"), cx);
            return false;
        }
        true
    }

    fn play_through_app(&mut self, position: Duration, cx: &mut Context<Self>) {
        let target = connect::devices()
            .into_iter()
            .filter(|d| d.is_spotify_app)
            .min_by_key(|d| match d.kind {
                connect::Kind::Computer => 0,
                connect::Kind::Phone => 1,
                _ => 2,
            });
        let text = match target {
            Some(device) => {
                if !self.send_queue_to(&device, position, cx) {
                    return;
                }
                crate::tr!(
                    "Spotify non lascia suonare questo account dentro LumiFi: la musica va all'app Spotify su «{}» e la comandi da qui.",
                    "Spotify doesn't let this account play inside LumiFi: the music goes to the Spotify app on “{}” and you control it from here.", "O Spotify não deixa esta conta tocar dentro do LumiFi: a música vai para o app do Spotify em “{}” e você controla daqui.", "Spotify n'autorise pas ce compte à jouer dans LumiFi : la musique va à l'application Spotify sur « {} » et vous la pilotez d'ici.", "Spotify lässt dieses Konto nicht in LumiFi abspielen: Die Musik geht an die Spotify-App auf „{}“ und du steuerst sie von hier.", "Spotify no deja que esta cuenta suene dentro de LumiFi: la música va a la app de Spotify en «{}» y la controlas desde aquí.",
                    device.name
                )
            }
            None => crate::i18n::t("Spotify non lascia suonare questo account dentro LumiFi. Apri l'app Spotify sul computer o sul telefono e riprova: LumiFi la comanderà da qui.").into(),
        };
        self.notify_user_for(text, 20, cx);
        self.notice_guide = soloist::supported();
        if soloist::offer_once() {
            self.open_guide(cx);
        }
    }

    /// The guide to Soloist, from where the user left it.
    pub fn open_guide(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        self.guide = Some(if !soloist::has_key() {
            GuideStep::Why
        } else {
            soloist::start();
            GuideStep::Link
        });
        cx.notify();
    }

    pub fn set_guide(&mut self, step: Option<GuideStep>, cx: &mut Context<Self>) {
        self.guide = step;
        cx.notify();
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
                .unwrap_or_else(|| crate::i18n::t("errore interno").into());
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
    /// It is the big one (or no bigger one exists).
    pub sharp: bool,
}

/// Like [`describe`], with the big cover (for the track playing). While that downloads, the
/// normal one, not `sharp`.
pub fn describe_large(path: &Path) -> Option<Describe> {
    let mut d = describe(path)?;
    let image = catalog()
        .read()
        .ok()?
        .tracks
        .get(track_id(path)?)?
        .image
        .clone();
    if let Some(image) = image {
        (d.cover, d.sharp) = covers::cover_large(&image);
    }
    Some(d)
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
        sharp: false,
    })
}

/// The Spotify album a track path belongs to, if it is known.
pub fn album_of(path: &Path) -> Option<String> {
    let id = track_id(path)?;
    let catalog = catalog().read().ok()?;
    let album = &catalog.tracks.get(id)?.album_id;
    (!album.is_empty()).then(|| album.clone())
}

/// The artists of the Spotify track at `path`, each with its id (for links to their pages).
pub fn artists_of(path: &Path) -> Option<Vec<(String, String)>> {
    let id = track_id(path)?;
    let catalog = catalog().read().ok()?;
    let track = catalog.tracks.get(id)?;
    let artists: Vec<(String, String)> = track
        .artists
        .iter()
        .zip(&track.artist_ids)
        .filter(|(_, id)| !id.is_empty())
        .map(|(name, id)| (name.clone(), id.clone()))
        .collect();
    (!artists.is_empty() && artists.len() == track.artists.len()).then_some(artists)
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
