//! Jam: listening together, each at home, each with their own Spotify account.
//!
//! The server (`server/jam`) keeps who is in, the shared queue and what plays since when; only
//! commands travel, never audio. While in a jam the player's buttons steer the jam, and this
//! module keeps the local player in step with the others (`sync`).

pub mod net;
pub mod protocol;
pub mod sync;

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, Global, SharedString, Task};

use protocol::{Permissions, Receive, Send, State, Track};
use sync::{Action, Clock, Local};

/// Where the Jam server runs; `LUMIFI_JAM_SERVER` overrides it (a local `wrangler dev`, say).
const DEFAULT_SERVER: &str = "https://lumifi-jam.leonardovalori04.workers.dev";

pub fn server() -> String {
    std::env::var("LUMIFI_JAM_SERVER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SERVER.to_owned())
        .trim_end_matches('/')
        .to_owned()
}

/// The link that opens a jam in LumiFi.
pub fn link(code: &str) -> String {
    format!("lumifi://jam/{code}")
}

/// A code typed or pasted: the code alone or a link to it.
pub fn parse_code(text: &str) -> Option<String> {
    let text = text.trim();
    let code = text
        .rsplit('/')
        .next()
        .unwrap_or(text)
        .trim()
        .to_ascii_uppercase();
    let letters = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    (code.len() == 6 && code.chars().all(|c| letters.contains(c))).then_some(code)
}

fn local_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Off,
    Connecting,
    On,
}

pub struct Jam {
    pub status: Status,
    pub code: Option<String>,
    /// This LumiFi's member id.
    pub you: Option<String>,
    pub state: Option<State>,
    /// Shown in the panel until the next action.
    pub error: Option<SharedString>,
    /// "Salvata come playlist" and the like.
    pub notice: Option<SharedString>,
    line: Option<net::Line>,
    clock: Clock,
    pings: u32,
    last_ping: i64,
    /// No new correction before this (local ms): the last one needs time to show.
    settle_until: i64,
    /// The track plays a hair faster or slower, to get in step.
    nudged: bool,
    /// The item open in the player.
    opened: Option<String>,
    /// When the playing item arrived (local ms).
    item_since: i64,
    /// The item this LumiFi already said it finished.
    ended_sent: Option<String>,
    _events: Option<Task<()>>,
    _ticker: Option<Task<()>>,
    _job: Option<Task<()>>,
    _resume: Option<Task<()>>,
}

pub struct GlobalJam(pub Entity<Jam>);
impl Global for GlobalJam {}

pub fn install(cx: &mut App) -> Entity<Jam> {
    let entity = cx.new(|_| Jam::new());
    cx.set_global(GlobalJam(entity.clone()));
    entity
}

pub fn jam(cx: &App) -> Option<Entity<Jam>> {
    cx.try_global::<GlobalJam>().map(|g| g.0.clone())
}

/// What the player's buttons ask for, sent to the jam while in one.
pub enum Steer {
    /// With the track on screen: in a silent jam, Play puts it on for everyone.
    TogglePlay(Option<PathBuf>),
    Next,
    Previous,
    Seek(Duration),
    SeekFraction(f32),
    Add(Vec<PathBuf>),
    /// Out of the queue: a position in the queue on screen (0 is the playing track).
    Remove(usize),
    /// Shuffle, repeat, reordering: not in a jam, where the queue is everyone's.
    Fixed,
}

/// While in a jam, the player's buttons go to it: true when the jam took the command.
pub fn steer(what: Steer, cx: &mut App) -> bool {
    let Some(jam) = jam(cx) else {
        return false;
    };
    if jam.read(cx).status != Status::On {
        return false;
    }
    jam.update(cx, |jam, cx| jam.steer(what, cx));
    true
}

impl Jam {
    fn new() -> Self {
        Self {
            status: Status::Off,
            code: None,
            you: None,
            state: None,
            error: None,
            notice: None,
            line: None,
            clock: Clock::default(),
            pings: 0,
            last_ping: 0,
            settle_until: 0,
            nudged: false,
            opened: None,
            item_since: 0,
            ended_sent: None,
            _events: None,
            _ticker: None,
            _job: None,
            _resume: None,
        }
    }

    pub fn is_host(&self) -> bool {
        self.you.is_some() && self.state.as_ref().and_then(|s| s.host.as_ref()) == self.you.as_ref()
    }

    pub fn permissions(&self) -> Permissions {
        self.state
            .as_ref()
            .map(|s| s.settings)
            .unwrap_or(Permissions {
                can_skip: true,
                can_pause: false,
                can_remove: false,
            })
    }

    pub fn can_skip(&self) -> bool {
        self.is_host() || self.permissions().can_skip
    }

    pub fn can_pause(&self) -> bool {
        self.is_host() || self.permissions().can_pause
    }

    /// Whether this LumiFi may take `item` (added by `by`) out of the queue.
    pub fn can_remove(&self, by: &str) -> bool {
        self.is_host() || self.permissions().can_remove || self.you.as_deref() == Some(by)
    }

    /// Server time now, in ms.
    pub fn server_now(&self) -> i64 {
        self.clock.server_now(local_ms())
    }

    pub fn round_trip(&self) -> Option<i64> {
        self.clock.round_trip()
    }

    // Joining and leaving -----------------------------------------------------------------

    /// A new jam, with this LumiFi as its host.
    pub fn create(&mut self, cx: &mut Context<Self>) {
        if self.status != Status::Off {
            return;
        }
        self.status = Status::Connecting;
        self.error = None;
        self.notice = None;
        cx.notify();
        let server = server();
        let job = cx.background_spawn(async move { net::create(&server) });
        self._job = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(code) => {
                    this.status = Status::Off;
                    this.join(&code, cx);
                }
                Err(error) => {
                    log::warn!("jam: cannot create: {error:#}");
                    this.status = Status::Off;
                    this.error = Some(
                        crate::tr!(
                            "Il server della Jam non risponde.",
                            "The Jam server does not answer."
                        )
                        .into(),
                    );
                    cx.notify();
                }
            });
        }));
    }

    /// Joins the jam of a link opened from outside. Already in one: it stays there and says so.
    pub fn join_link(&mut self, code: &str, cx: &mut Context<Self>) {
        if self.status == Status::Off {
            self.join(code, cx);
        } else if self.code.as_deref() != Some(code) {
            self.notice = Some(
                crate::tr!(
                    "Sei già in una Jam: esci, poi entra con il codice {code}.",
                    "You are already in a Jam: leave it, then join with the code {code}."
                )
                .into(),
            );
            cx.notify();
        }
    }

    /// Joins the jam with this code (or link).
    pub fn join(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.status != Status::Off {
            return;
        }
        let Some(code) = parse_code(text) else {
            self.error = Some(
                crate::tr!(
                    "Il codice è di 6 lettere e numeri.",
                    "The code is 6 letters and digits."
                )
                .into(),
            );
            cx.notify();
            return;
        };
        self.status = Status::Connecting;
        self.error = None;
        self.notice = None;
        self.clock = Clock::default();
        self.pings = 0;
        self.last_ping = 0;
        self.settle_until = 0;
        self.opened = None;
        self.ended_sent = None;
        let (line, mut events) = net::connect(&server(), &code);
        line.send(Send::Hello {
            name: profile_name(),
            service: "spotify".into(),
        });
        self.line = Some(line);
        self.code = Some(code);
        self._events = Some(cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                if this.update(cx, |this, cx| this.event(event, cx)).is_err() {
                    break;
                }
            }
        }));
        self._ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if let Some(line) = &self.line {
            line.send(Send::Leave);
        }
        self.reset(cx);
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        crate::playback::playback(cx).update(cx, |p, cx| p.jam_leave(cx));
        self.status = Status::Off;
        self.line = None;
        self.state = None;
        self.you = None;
        self.code = None;
        self._events = None;
        self._ticker = None;
        self._resume = None;
    }

    fn send(&self, message: Send) {
        if let Some(line) = &self.line {
            line.send(message);
        }
    }

    fn event(&mut self, event: net::Event, cx: &mut Context<Self>) {
        match event {
            net::Event::Message(message) => match *message {
                Receive::Welcome { you, state } => {
                    self.you = Some(you);
                    self.status = Status::On;
                    crate::playback::playback(cx).update(cx, |p, cx| p.jam_enter(cx));
                    self.changed(state, cx);
                }
                Receive::State { state } => self.changed(state, cx),
                Receive::Pong { t0, server } => {
                    self.clock.sample(t0, server, local_ms());
                }
                Receive::Error { code, message } => {
                    log::info!("jam: {code} {message}");
                    self.error = Some(
                        match code.as_str() {
                            "not_allowed" => crate::tr!(
                                "Chi ha creato la Jam non lo permette.",
                                "The jam's host does not allow it."
                            ),
                            "bad_track" => crate::tr!(
                                "Questo brano non si può condividere.",
                                "This track cannot be shared."
                            ),
                            _ => {
                                crate::tr!("La Jam ha risposto: {code}", "The jam answered: {code}")
                            }
                        }
                        .into(),
                    );
                }
            },
            net::Event::Closed(why) => {
                if self.status != Status::Off {
                    log::warn!("jam: line closed: {why}");
                    self.error = Some(if self.status == Status::Connecting {
                        crate::tr!(
                            "Jam non trovata, o il server non risponde.",
                            "Jam not found, or the server does not answer."
                        )
                        .into()
                    } else {
                        crate::tr!("Connessione alla Jam persa.", "Lost the jam's connection.")
                            .into()
                    });
                    self.reset(cx);
                }
            }
        }
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        // Pings wait for the line to be open: queued ones would measure the wait, not the trip.
        if self.status != Status::On {
            return;
        }
        // The clock: a few quick pings at first, then one every ten seconds.
        let now = local_ms();
        let every = if self.pings < 6 { 300 } else { 10_000 };
        if now - self.last_ping >= every {
            self.last_ping = now;
            self.pings += 1;
            self.send(Send::Ping { t0: now });
        }
        if self.clock.is_known() && now >= self.settle_until {
            self.follow(cx);
        }
    }

    // Playing in step ---------------------------------------------------------------------

    /// The jam's state changed: the queue on screen follows, and so does the player, at once.
    fn changed(&mut self, state: State, cx: &mut Context<Self>) {
        let before = self.state.as_ref().and_then(|s| s.playing.as_ref());
        if before != state.playing.as_ref() {
            self.settle_until = 0;
            self._resume = None;
        }
        if before.map(|p| &p.item) != state.playing.as_ref().map(|p| &p.item) {
            self.item_since = local_ms();
        }
        // Tracks the others added may be unknown here: ask Spotify for title and cover.
        let ids = state
            .playing
            .iter()
            .map(|p| &p.track)
            .chain(state.queue.iter().map(|i| &i.track))
            .filter_map(|t| t.spotify.as_deref());
        let mut paths = Vec::new();
        for id in ids {
            crate::spotify::ensure_track_known(id);
            paths.push(crate::spotify::track_path(id));
        }
        self.state = Some(state);
        crate::playback::playback(cx).update(cx, |p, cx| p.jam_queue(paths, cx));
    }

    /// Brings the local player where the jam is.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let playback = crate::playback::playback(cx);
        let Some(playing) = self.state.as_ref().and_then(|s| s.playing.clone()) else {
            // Nothing plays any more (the last track was skipped): silence here too.
            if self.opened.take().is_some() {
                playback.update(cx, |p, cx| p.jam_run(false, cx));
            }
            return;
        };
        let Some(path) = playing
            .track
            .spotify
            .as_deref()
            .map(crate::spotify::track_path)
        else {
            return;
        };
        let at = local_ms();
        let target = sync::target(&playing, self.server_now());
        let same = self.opened.as_ref() == Some(&playing.item);
        let (local, end, finished, failed) = {
            let p = playback.read(cx);
            let end = p
                .now()
                .filter(|_| same)
                .and_then(|n| n.duration)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(playing.track.duration as i64);
            (
                Local {
                    same_track: same,
                    opening: same && p.is_loading(),
                    running: same && p.is_loaded() && !p.is_paused(),
                    position: p.position().as_millis() as i64,
                    nudged: self.nudged,
                },
                end,
                same && p.is_finished(),
                same && !p.is_loaded() && !p.is_loading(),
            )
        };
        // The end: let the track finish by itself, then say so once.
        if target.running && (finished || target.position >= end - 1500) {
            if finished && self.ended_sent.as_ref() != Some(&playing.item) {
                self.ended_sent = Some(playing.item.clone());
                self.send(Send::Ended {
                    item: playing.item.clone(),
                });
            }
            // Finished but the jam went back (a seek): open again below.
            if target.position >= end - 1500 {
                self.nudge(0, cx);
                return;
            }
        }
        // It would not open: try again, but not ten times a second.
        if failed {
            self.opened = None;
            self.settle_until = at + 5000;
            return;
        }
        // A track never met before: a moment for its title and cover to arrive.
        if !same && crate::spotify::describe(&path).is_none() && at - self.item_since < 1500 {
            return;
        }
        let remote = lumifi_engine::is_remote(&path);
        let action = sync::plan(target, local, remote);
        if action != Action::Nothing {
            log::debug!("jam: {action:?} (target {target:?}, local {local:?})");
        }
        self.nudge(
            match action {
                Action::Nudge(millionths) => millionths,
                _ => 0,
            },
            cx,
        );
        match action {
            Action::Nothing | Action::Nudge(_) => {}
            Action::Open(ms) => {
                let position = Duration::from_millis(ms.max(0) as u64);
                log::info!(
                    "jam: open at {ms} ms ({} ms from the others)",
                    local.position - target.position
                );
                self.opened = Some(playing.item.clone());
                playback.update(cx, |p, cx| p.jam_open(&path, position, cx));
                self.settle_until = at + 300;
            }
            Action::Pause => {
                playback.update(cx, |p, cx| p.jam_run(false, cx));
                self.settle_until = at + 300;
            }
            Action::Resume => {
                playback.update(cx, |p, cx| p.jam_run(true, cx));
                self.settle_until = at + 600;
            }
            Action::ResumeIn(ms) => {
                // The ticker comes every 100 ms: the last stretch is timed exactly.
                if ms <= 150 {
                    self.resume_after(ms, cx);
                    self.settle_until = at + ms + 600;
                }
            }
            Action::Wait(ms) => {
                playback.update(cx, |p, cx| p.jam_run(false, cx));
                self.resume_after(ms, cx);
                self.settle_until = at + ms + 600;
            }
        }
    }

    fn nudge(&mut self, millionths: i32, cx: &mut Context<Self>) {
        let on = millionths != 0;
        if on || self.nudged {
            self.nudged = on;
            crate::playback::playback(cx).read(cx).jam_nudge(millionths);
        }
    }

    fn resume_after(&mut self, ms: i64, cx: &mut Context<Self>) {
        let wait = Duration::from_millis(ms.max(0) as u64);
        self._resume = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                if this.status == Status::On {
                    let playback = crate::playback::playback(cx);
                    playback.update(cx, |p, cx| p.jam_run(true, cx));
                }
            });
        }));
    }

    // Commands ----------------------------------------------------------------------------

    fn steer(&mut self, what: Steer, cx: &mut Context<Self>) {
        self.error = None;
        self.notice = None;
        let playing = self.state.as_ref().and_then(|s| s.playing.clone());
        match what {
            Steer::TogglePlay(shown) => match (playing, shown) {
                (Some(p), _) => self.send(if p.paused { Send::Resume } else { Send::Pause }),
                (None, Some(path)) => self.add(&[path]),
                (None, None) => {}
            },
            Steer::Next => self.send(Send::Skip),
            Steer::Previous => self.send(Send::Seek { position: 0 }),
            Steer::Seek(position) => self.send(Send::Seek {
                position: position.as_millis() as i64,
            }),
            Steer::SeekFraction(fraction) => {
                if let Some(p) = playing {
                    let ms = p.track.duration as f32 * fraction.clamp(0.0, 1.0);
                    self.send(Send::Seek {
                        position: ms as i64,
                    });
                }
            }
            Steer::Add(paths) => self.add(&paths),
            Steer::Remove(position) => {
                let item = self.state.as_ref().and_then(|s| {
                    s.queue
                        .iter()
                        .filter(|i| i.track.spotify.is_some())
                        .nth(position.checked_sub(1)?)
                        .map(|i| i.item.clone())
                });
                if let Some(item) = item {
                    self.send(Send::Remove { item });
                }
            }
            Steer::Fixed => {
                self.error = Some(
                    crate::tr!(
                        "Nella Jam la coda è di tutti: va in ordine.",
                        "In a jam the queue is everyone's: it plays in order."
                    )
                    .into(),
                );
            }
        }
        cx.notify();
    }

    /// Adds tracks to the jam's queue; only Spotify tracks can be shared.
    pub fn add(&mut self, paths: &[PathBuf]) {
        let mut skipped = 0;
        for path in paths {
            match shared_track(path) {
                Some(track) => self.send(Send::Add { track }),
                None => skipped += 1,
            }
        }
        if skipped > 0 {
            self.error = Some(
                crate::tr!(
                    "Nella Jam vanno solo brani Spotify.",
                    "Only Spotify tracks can go in a jam."
                )
                .into(),
            );
        }
    }

    pub fn skip(&mut self, cx: &mut Context<Self>) {
        self.steer(Steer::Next, cx);
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        self.steer(Steer::TogglePlay(None), cx);
    }

    pub fn remove(&mut self, item: &str, cx: &mut Context<Self>) {
        self.send(Send::Remove {
            item: item.to_owned(),
        });
        cx.notify();
    }

    /// Host only: what the guests may do.
    pub fn set_permissions(&mut self, permissions: Permissions, cx: &mut Context<Self>) {
        self.send(Send::Settings(permissions));
        if let Some(state) = &mut self.state {
            state.settings = permissions;
        }
        cx.notify();
    }

    /// "Salva la Jam come playlist": what played, then what is playing.
    pub fn save_as_playlist(&mut self, cx: &mut Context<Self>) {
        let Some(state) = &self.state else {
            return;
        };
        let tracks: Vec<String> = state
            .played
            .iter()
            .chain(state.playing.as_ref().map(|p| &p.track))
            .filter_map(|t| t.spotify.clone())
            .collect();
        if tracks.is_empty() {
            self.notice =
                Some(crate::tr!("Non è ancora suonato niente.", "Nothing has played yet.").into());
            cx.notify();
            return;
        }
        let date = chrono::Local::now().format("%d/%m/%Y").to_string();
        let name = crate::tr!("Jam del {date}", "Jam of {date}");
        self.notice = Some(crate::tr!("Salvataggio…", "Saving…").into());
        cx.notify();
        let job = cx.background_spawn(async move {
            use crate::spotify::playlists;
            let id = playlists::create(playlists::Details {
                name: Some(name),
                ..Default::default()
            })?;
            playlists::add_tracks(&id, &tracks)?;
            anyhow::Ok(())
        });
        self._job = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.notice = Some(match result {
                    Ok(()) => crate::tr!(
                        "Salvata tra le tue playlist.",
                        "Saved among your playlists."
                    )
                    .into(),
                    Err(error) => {
                        log::warn!("jam: cannot save: {error:#}");
                        crate::tr!("Non sono riuscito a salvarla.", "Could not save it.").into()
                    }
                });
                cx.notify();
            });
        }));
    }
}

/// The name the others see: the Spotify profile's.
fn profile_name() -> String {
    crate::spotify::catalog()
        .read()
        .ok()
        .and_then(|c| c.user.as_ref().map(|u| u.name.clone()))
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "LumiFi".into())
}

/// A Spotify track as the jam shares it.
fn shared_track(path: &Path) -> Option<Track> {
    let id = crate::spotify::track_id(path)?;
    let catalog = crate::spotify::catalog().read().ok()?;
    let track = catalog.tracks.get(id)?;
    Some(Track {
        title: track.title.clone(),
        artists: track.artists.clone(),
        duration: track.duration_ms,
        isrc: None,
        spotify: Some(id.to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!(parse_code(" xdkdz8 "), Some("XDKDZ8".into()));
        assert_eq!(parse_code("lumifi://jam/XDKDZ8"), Some("XDKDZ8".into()));
        assert_eq!(parse_code("XDKDZ"), None);
        // No 0, O, 1, I, L: they read alike.
        assert_eq!(parse_code("XDKDZO"), None);
    }
}
