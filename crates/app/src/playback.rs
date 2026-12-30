//! What is playing, shared by every window: the queue, the player, volume and the state of the
//! controls. The mini player and the library window both observe this one entity, so the music
//! never depends on which window is open.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, Global, Image, ImageFormat, SharedString, Task};
use lumifi_engine::{Artwork, Engine, Loaded, Source};

use crate::queue::{Queue, QueueState, Repeat, collect_audio};
use crate::settings::{GlobalSettings, Paths};

/// Paths handed over by the system ("Open with LumiFi") until playback picks them up.
static OPENED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

pub fn queue_opened_paths(paths: Vec<PathBuf>) {
    if let Ok(mut pending) = OPENED.lock() {
        pending.extend(paths);
    }
}

/// What the windows show about the loaded track.
pub struct NowPlaying {
    pub path: PathBuf,
    pub title: SharedString,
    pub artist: Option<SharedString>,
    pub album: Option<SharedString>,
    /// Lyrics written in the file's tags, if any.
    pub lyrics: Option<String>,
    /// "Artist · Album", or the folder name when the file has no tags.
    pub subtitle: SharedString,
    pub cover: Option<Arc<Image>>,
    /// The cover is the big one: no sharper one to wait for.
    pub sharp: bool,
    pub duration: Option<Duration>,
    /// "FLAC · 24/96", "MP3 · 44,1 kHz".
    pub quality: SharedString,
}

/// What was playing, saved so the next launch can pick it up again.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Session {
    queue: QueueState,
    position_ms: u64,
}

/// How many of the next Spotify tracks open ahead.
const PREPARE_AHEAD: usize = 3;

pub struct Playback {
    /// Scrolling not yet turned into volume steps (touchpads send small deltas).
    wheel: f32,
    queue: Queue,
    engine: Engine,
    /// A track is open in the engine.
    loaded: bool,
    /// The track queued in the engine to follow without a pause.
    gapless_next: Option<PathBuf>,
    /// The engine's `track_index` the app has caught up with.
    heard_index: usize,
    /// "Ascolta senza": the equalizer is skipped for a moment, to compare.
    eq_bypass: bool,
    now: Option<NowPlaying>,
    paused: bool,
    volume: f32,
    muted: bool,
    error: Option<SharedString>,
    /// Position at the last notification, so observers redraw only when the clock moved.
    notified_position: Duration,
    /// The queue length at which `top_up` last found nothing to add.
    top_up_exhausted: Option<usize>,
    /// In a jam: the user's own queue and position, put back when the jam ends.
    before_jam: Option<Session>,
    /// Something on screen follows the music closely (synced lyrics): redraw four times a
    /// second instead of once.
    fine_clock: std::cell::Cell<bool>,
    /// Position at the last session save.
    saved_position: Duration,
    /// A Spotify track being opened in the background: it starts when ready.
    pending: Option<PathBuf>,
    /// The place it opens at: asked twice for the same one, it opens once.
    pending_at: Duration,
    _pending: Option<Task<()>>,
    /// Another device is commanding LumiFi, or LumiFi is being stopped: the controls act here,
    /// never on the device that has the music.
    here: bool,
    /// A Spotify track this account can't open here, paused: where it was.
    parked: Option<(PathBuf, Duration)>,
    /// Spotify tracks skipped in a row because they would not open (as Spotify skips them).
    skipped: u8,
    _prefetch: Option<Task<()>>,
    /// The tracks last opened ahead.
    prepared_ahead: Vec<PathBuf>,
    executor: gpui::BackgroundExecutor,
    cover_ticks: u32,
    /// The music on another device that LumiFi's buttons control (Soloist, the phone…): what
    /// the windows show instead of LumiFi's own.
    elsewhere: Option<Elsewhere>,
    /// The other device's volume before the mute button put it at zero.
    unmute_to: f32,
    _ticker: Task<()>,
}

/// What another device plays, as the windows show it.
pub struct Elsewhere {
    pub device: String,
    state: crate::spotify::connect::RemoteNow,
    now: Option<NowPlaying>,
    volume: f32,
}

impl Elsewhere {
    /// What changes on screen: a new value means a redraw.
    fn look(&self) -> (Option<String>, bool, i32, bool, i64, bool) {
        (
            self.state.track.clone(),
            self.state.paused,
            (self.volume * 100.).round() as i32,
            self.state.shuffle,
            self.state.position_now_ms() / 1000,
            self.now.as_ref().is_some_and(|n| n.cover.is_some()),
        )
    }

    fn position(&self) -> Duration {
        Duration::from_millis(self.state.position_now_ms().max(0) as u64)
    }
}

/// Lets any part of the app reach the one `Playback`.
pub struct GlobalPlayback(pub Entity<Playback>);
impl Global for GlobalPlayback {}

pub fn playback(cx: &App) -> Entity<Playback> {
    cx.global::<GlobalPlayback>().0.clone()
}

impl Playback {
    pub fn install(volume: f32, cx: &mut App) -> Entity<Playback> {
        let entity = cx.new(|cx| Playback::new(volume, cx));
        cx.set_global(GlobalPlayback(entity.clone()));
        entity
    }

    fn new(volume: f32, cx: &mut Context<Self>) -> Self {
        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        });
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9);
        Self {
            wheel: 0.0,
            queue: Queue::new(seed ^ crate::queue::Rng::from_entropy().next_u64()),
            engine: Engine::new(),
            loaded: false,
            gapless_next: None,
            heard_index: 0,
            eq_bypass: false,
            now: None,
            paused: true,
            volume: volume.clamp(0.0, 1.0),
            muted: false,
            error: None,
            notified_position: Duration::ZERO,
            fine_clock: std::cell::Cell::new(false),
            top_up_exhausted: None,
            before_jam: None,
            saved_position: Duration::ZERO,
            pending: None,
            pending_at: Duration::ZERO,
            _pending: None,
            here: false,
            parked: None,
            skipped: 0,
            _prefetch: None,
            prepared_ahead: Vec::new(),
            executor: cx.background_executor().clone(),
            cover_ticks: 0,
            elsewhere: None,
            unmute_to: 0.5,
            _ticker: ticker,
        }
    }

    // Reading -----------------------------------------------------------------------------

    pub fn now(&self) -> Option<&NowPlaying> {
        self.now.as_ref()
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Asks for redraws four times a second (true) or once (false); see `tick`.
    pub fn set_fine_clock(&self, on: bool) {
        self.fine_clock.set(on);
    }

    /// The live spectrum for the equalizer: `bands` levels in dB from 20 Hz to 20 kHz.
    pub fn spectrum(&self, bands: usize) -> Vec<f32> {
        if self.paused || !self.loaded {
            return vec![-120.0; bands];
        }
        self.engine.spectrum(bands)
    }

    /// Starts or stops collecting audio for [`Playback::spectrum`].
    pub fn set_spectrum(&self, on: bool) {
        self.engine.set_spectrum(on);
    }

    /// The volume the user set (0 to 1), ignoring mute.
    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// The gain that reaches the speakers: 0 when muted. The slider follows the ear, not the
    /// amplitude: a cube gives about −18 dB at half way and −60 dB near the bottom, so every
    /// step of the slider sounds about as big as the last.
    pub fn effective_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            perceptual_gain(self.volume)
        }
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn repeat(&self) -> Repeat {
        self.queue.repeat
    }

    pub fn is_shuffled(&self) -> bool {
        self.queue.is_shuffled()
    }

    pub fn error(&self) -> Option<SharedString> {
        self.error.clone()
    }

    pub fn current_path(&self) -> Option<&Path> {
        self.now.as_ref().map(|n| n.path.as_path())
    }

    pub fn position(&self) -> Duration {
        if self.loaded {
            self.engine.position()
        } else {
            self.parked
                .as_ref()
                .filter(|(path, _)| self.current_path() == Some(path))
                .map_or(Duration::ZERO, |(_, at)| *at)
        }
    }

    /// The output device and the rate the stream runs at, while something is loaded.
    pub fn output_description(&self) -> Option<(String, u32)> {
        self.engine.output_description()
    }

    /// How far through the track, from 0 to 1.
    pub fn progress(&self) -> f32 {
        match self.now.as_ref().and_then(|n| n.duration) {
            Some(total) if !total.is_zero() => {
                (self.position().as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    // What the windows show ----------------------------------------------------------------
    //
    // LumiFi's own music, or the music of the device its buttons control.

    pub fn elsewhere(&self) -> Option<&Elsewhere> {
        self.elsewhere.as_ref()
    }

    pub fn shown_now(&self) -> Option<&NowPlaying> {
        match &self.elsewhere {
            Some(e) => e.now.as_ref(),
            None => self.now.as_ref(),
        }
    }

    pub fn shown_paused(&self) -> bool {
        self.elsewhere
            .as_ref()
            .map_or(self.paused, |e| e.state.paused)
    }

    pub fn shown_position(&self) -> Duration {
        self.elsewhere
            .as_ref()
            .map_or_else(|| self.position(), Elsewhere::position)
    }

    pub fn shown_progress(&self) -> f32 {
        match &self.elsewhere {
            Some(e) if e.state.duration_ms > 0 => {
                (e.state.position_now_ms() as f32 / e.state.duration_ms as f32).clamp(0.0, 1.0)
            }
            Some(_) => 0.0,
            None => self.progress(),
        }
    }

    /// The volume set, ignoring mute.
    pub fn shown_volume(&self) -> f32 {
        self.elsewhere.as_ref().map_or(self.volume, |e| e.volume)
    }

    pub fn shown_muted(&self) -> bool {
        self.elsewhere.is_none() && self.muted
    }

    pub fn shown_shuffled(&self) -> bool {
        self.elsewhere
            .as_ref()
            .map_or_else(|| self.is_shuffled(), |e| e.state.shuffle)
    }

    /// Catches up with the device LumiFi's buttons control: what it plays, and the queue here
    /// moves to the same track, so the queue shows it and taking the music back goes on from
    /// there. Redraws when something on screen changes, the clock included.
    pub fn follow_elsewhere(&mut self, cx: &mut Context<Self>) {
        let remote = if self.controls_remote() {
            crate::spotify::connect::in_charge()
        } else {
            None
        };
        let before = self.elsewhere.as_ref().map(Elsewhere::look);
        let Some((device, state)) = remote else {
            if self.elsewhere.take().is_some() {
                cx.notify();
            }
            return;
        };
        let path = state.track.as_deref().map(crate::spotify::track_path);
        let mut shown = self.elsewhere.take().and_then(|e| e.now);
        // A new track, or one whose title or cover wasn't known yet (looked up in the
        // background); not more than about once a second for those.
        self.cover_ticks = self.cover_ticks.wrapping_add(1);
        let stale = match (&shown, &path) {
            (Some(now), Some(path)) => {
                &now.path != path
                    || ((now.cover.is_none() || (!now.sharp && has_large_cover(path)))
                        && self.cover_ticks.is_multiple_of(4))
            }
            (None, Some(_)) => true,
            (_, None) => false,
        };
        if stale && let Some(path) = &path {
            if let Some(id) = state.track.as_deref() {
                crate::spotify::ensure_track_known(id);
            }
            let mut fresh = describe_remote(path);
            if let Some(now) = &mut fresh
                && state.duration_ms > 0
            {
                now.duration = Some(Duration::from_millis(state.duration_ms as u64));
            }
            if fresh.is_some() || shown.as_ref().is_some_and(|n| &n.path != path) {
                if let Some(cover) = shown.take().and_then(|n| n.cover)
                    && self.now.as_ref().and_then(|n| n.cover.as_ref()) != Some(&cover)
                {
                    cover.remove_asset(cx);
                }
                shown = fresh;
            }
        }
        if path.is_none() {
            shown = None;
        }
        // The queue here goes to the same track, if it has it.
        if let Some(path) = &path {
            if self.current_path() != Some(path.as_path()) {
                let (list, at) = self.queue.upcoming();
                let found = list
                    .iter()
                    .enumerate()
                    .skip(at + 1)
                    .chain(list.iter().enumerate().take(at).rev())
                    .find(|(_, p)| **p == path.as_path())
                    .map(|(i, _)| i);
                if let Some(i) = found {
                    let _ = self.queue.jump_to(i);
                    if self.loaded {
                        self.engine.clear();
                        self.loaded = false;
                    }
                    self.paused = true;
                    self.set_now(describe_remote(path), cx);
                    self.queue_gapless();
                    self.save_session();
                    cx.notify();
                }
            }
            if self.current_path() == Some(path.as_path()) && !self.loaded {
                let at = Duration::from_millis(state.position_now_ms().max(0) as u64);
                self.parked = Some((path.clone(), at));
            }
        }
        let elsewhere = Elsewhere {
            device: device.name,
            volume: device.volume,
            state,
            now: shown,
        };
        if before != Some(elsewhere.look()) {
            cx.notify();
        }
        self.elsewhere = Some(elsewhere);
    }

    // Starting music ----------------------------------------------------------------------

    /// Replaces the queue with `paths` (files or folders) and starts playing.
    pub fn open_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let tracks = collect_audio(&paths);
        if tracks.is_empty() {
            if !paths.is_empty() {
                self.error = Some(crate::i18n::t("Nessun file audio qui dentro").into());
                cx.notify();
            }
            return;
        }
        self.play_list(tracks, 0, cx);
    }

    /// Plays `tracks` starting from the one at `start`.
    pub fn play_list(&mut self, tracks: Vec<PathBuf>, start: usize, cx: &mut Context<Self>) {
        // In a jam, a track picked goes to the jam's queue.
        if let Some(track) = tracks.get(start).cloned()
            && crate::jam::steer(crate::jam::Steer::Add(vec![track]), cx)
        {
            return;
        }
        if tracks.is_empty() {
            return;
        }
        // Another device is playing Spotify: Spotify tracks start there.
        if self.controls_remote() && tracks.iter().all(|t| crate::spotify::is_spotify(t)) {
            let ids: Vec<String> = tracks
                .iter()
                .filter_map(|t| crate::spotify::track_id(t).map(str::to_owned))
                .collect();
            if let Some((device, _)) = crate::spotify::connect::in_charge() {
                if let Err(error) = crate::spotify::connect::remote_play(&device.id, &ids, start, 0)
                {
                    log::warn!("spotify connect: {error:#}");
                    return;
                }
                // The queue here follows, ready and paused: it shows what the other device
                // plays, and taking the music back starts from there.
                self.play_list_from(tracks, start, Duration::ZERO, false, cx);
                return;
            }
        }
        self.play_list_from(tracks, start, Duration::ZERO, true, cx);
    }

    /// Replaces the queue and opens `start` at `position`, playing or paused.
    pub fn play_list_from(
        &mut self,
        tracks: Vec<PathBuf>,
        start: usize,
        position: Duration,
        play: bool,
        cx: &mut Context<Self>,
    ) {
        if tracks.is_empty() {
            return;
        }
        self.queue.replace_at(tracks, start);
        if let Some(path) = self.queue.current().map(Path::to_path_buf) {
            self.load(&path, position, play, cx);
        }
    }

    /// Another device is playing Spotify and LumiFi has no music of its own going: the buttons
    /// go to that device.
    pub fn controls_remote(&self) -> bool {
        // In a jam only Soloist counts, playing the jam's track: what the phone does is not
        // the jam.
        if self.before_jam.is_some() {
            return !self.here
                && crate::spotify::soloist::takes_over()
                && crate::spotify::connect::in_charge().is_some_and(|(device, now)| {
                    crate::spotify::soloist::device().is_some_and(|mine| mine.id == device.id)
                        && now.track.as_deref()
                            == self.current_path().and_then(crate::spotify::track_id)
                });
        }
        !self.here
            && crate::spotify::connect::in_charge().is_some()
            && self.current_path().is_none_or(|p| {
                crate::spotify::is_spotify(p)
                    && (self.paused || !(self.loaded || self.pending.is_some()))
            })
    }

    /// Runs `act` with the controls acting on LumiFi itself, whatever device has the music.
    pub fn act_here(&mut self, act: impl FnOnce(&mut Self)) {
        self.here = true;
        act(self);
        self.here = false;
    }

    /// Changes the playing track's description. The old cover leaves gpui's image cache, which
    /// otherwise keeps every cover ever shown decoded in memory.
    fn set_now(&mut self, now: Option<NowPlaying>, cx: &mut Context<Self>) {
        if let Some(new) = &now
            && self.now.as_ref().is_none_or(|old| old.path != new.path)
        {
            crate::history::record(&new.path);
        }
        if let Some(old) = std::mem::replace(&mut self.now, now)
            && let Some(cover) = old.cover
        {
            cover.remove_asset(cx);
        }
    }

    /// A Spotify track that started without its cover (still downloading): put it in when it
    /// arrives. Checked about once a second.
    fn late_cover(&mut self, cx: &mut Context<Self>) {
        self.cover_ticks = self.cover_ticks.wrapping_add(1);
        if !self.cover_ticks.is_multiple_of(20) {
            return;
        }
        let Some(now) = self.now.as_ref() else {
            return;
        };
        if (now.cover.is_some() && now.sharp) || !crate::spotify::is_spotify(&now.path) {
            return;
        }
        let Some(d) = crate::spotify::describe_large(&now.path) else {
            return;
        };
        // The small one is there already: only the big one is news.
        if now.cover.is_some() && !d.sharp {
            return;
        }
        let Some(file) = d.cover else {
            return;
        };
        let cover = std::fs::read(file).ok().and_then(|data| {
            cover_image(&Artwork {
                media_type: Some("image/jpeg".into()),
                data,
            })
        });
        if let (Some(cover), Some(now)) = (cover, self.now.as_mut()) {
            now.sharp = d.sharp;
            if let Some(old) = now.cover.replace(cover) {
                old.remove_asset(cx);
            }
            cx.notify();
        }
    }

    /// A Spotify track is being opened (the windows can say "Caricamento…").
    pub fn is_loading(&self) -> bool {
        self.pending.is_some()
    }

    /// Opens `path` at `start`. Keeps the player paused when `play` is false.
    fn load(&mut self, path: &Path, start: Duration, play: bool, cx: &mut Context<Self>) {
        if self.pending.as_deref() == Some(path) && self.pending_at == start {
            self.paused = !play;
            cx.notify();
            return;
        }
        log::info!("load {} at {:?} (play: {play})", path.display(), start);
        self.parked = None;
        // Spotify: open it in the background, up to its place (it all needs the network, and the
        // window would stop answering), then load it here.
        if lumifi_engine::is_remote(path) {
            self.engine.clear();
            self.loaded = false;
            self.gapless_next = None;
            if self.now.as_ref().is_none_or(|n| n.path != path) {
                self.set_now(describe_remote(path), cx);
            }
            self.paused = !play;
            self.error = None;
            // Spotify has already refused this account and Soloist plays for it: asking again
            // would only make every click wait for the same answer.
            if crate::spotify::soloist::takes_over() {
                self.pending = None;
                self._pending = None;
                self.refused(path.to_path_buf(), start, play, cx);
                return;
            }
            self.pending = Some(path.to_path_buf());
            self.pending_at = start;
            let wanted = path.to_path_buf();
            // The device chosen in the settings counts for the output opened ahead.
            self.apply_audio_settings(cx);
            let job = {
                let path = wanted.clone();
                let plan = self.engine.output_plan();
                cx.background_spawn(async move {
                    crate::spotify::stream::prepare(&path)?;
                    anyhow::Ok(Engine::open_with(&path, start, &plan)?)
                })
            };
            self._pending = Some(cx.spawn(async move |this, cx| {
                let result = job.await;
                let _ = this.update(cx, |this, cx| {
                    if this.pending.as_deref() != Some(wanted.as_path()) {
                        return;
                    }
                    this.pending = None;
                    // Paused or resumed while it was opening.
                    let play = !this.paused;
                    match result {
                        Ok(opened) => {
                            this.apply_audio_settings(cx);
                            this.engine.set_volume(this.effective_volume());
                            let loaded = this.engine.load_opened(opened, play);
                            this.loaded(&wanted, loaded, play, cx);
                        }
                        Err(error) if error.is::<crate::spotify::stream::KeyRefused>() => {
                            this.refused(wanted, start, play, cx)
                        }
                        Err(error) => {
                            log::warn!("cannot open {}: {error:#}", wanted.display());
                            this.error = Some(SharedString::from(format!("Spotify: {error}")));
                            // While playing, a track that will not open is skipped, as Spotify
                            // does. Ten in a row and it stops.
                            if play
                                && this.skipped < 10
                                && let Some(next) = this.queue.skip_forward().map(Path::to_path_buf)
                            {
                                this.skipped += 1;
                                this.load(&next, Duration::ZERO, true, cx);
                                return;
                            }
                            this.skipped = 0;
                            this.paused = true;
                            cx.notify();
                        }
                    }
                });
            }));
            cx.notify();
            return;
        }
        self.pending = None;
        self._pending = None;
        // Soloist plays on this computer too: not both at once.
        if play && crate::spotify::soloist::is_playing() {
            let _ = crate::spotify::connect::remote_pause();
        }
        self.apply_audio_settings(cx);
        self.engine.set_volume(self.effective_volume());
        let loaded = self.engine.load(path, start, play);
        self.loaded(path, loaded, play, cx);
    }

    /// Spotify doesn't let this account play here: the music goes elsewhere (Soloist or the
    /// Spotify app), from the same point. Only when it was to play: a track reopened paused waits.
    fn refused(&mut self, path: PathBuf, start: Duration, play: bool, cx: &mut Context<Self>) {
        self.skipped = 0;
        self.paused = true;
        self.parked = Some((path, start));
        if self.before_jam.is_some() {
            self.error = Some(
                crate::i18n::t(
                    "Spotify non lascia suonare LumiFi con questo account: per sentire la Jam configura Soloist, da Impostazioni › Servizi.",
                )
                .into(),
            );
        } else if play {
            cx.defer(move |cx| {
                crate::spotify::spotify(cx).update(cx, |s, cx| s.play_elsewhere(start, cx))
            });
        }
        cx.notify();
    }

    /// The engine took the track, or could not.
    fn loaded(
        &mut self,
        path: &Path,
        loaded: lumifi_engine::Result<Loaded>,
        play: bool,
        cx: &mut Context<Self>,
    ) {
        match loaded {
            Ok(loaded) => {
                let same_track = self.now.as_ref().is_some_and(|n| n.path == path);
                if !same_track {
                    self.set_now(Some(describe(&loaded)), cx);
                }
                self.loaded = true;
                self.paused = !play;
                self.error = None;
                self.skipped = 0;
                self.gapless_next = None;
                self.heard_index = 0;
                self.queue_gapless();
                self.save_session();
            }
            Err(error) => {
                log::warn!("cannot play {}: {error}", path.display());
                self.error = Some(SharedString::from(match crate::spotify::describe(path) {
                    // Spotify: the title and why, so it can be told apart from a bad file.
                    Some(d) => crate::tr!(
                        "Non riesco a suonare «{}»: {error}",
                        "Can't play “{}”: {error}",
                        "Não foi possível tocar “{}”: {error}",
                        "Impossible de lire « {} » : {error}",
                        "„{}“ lässt sich nicht abspielen: {error}",
                        "No se puede reproducir «{}»: {error}",
                        d.title
                    ),
                    None => crate::tr!(
                        "Non riesco a suonare {}",
                        "Can't play {}",
                        "Não foi possível tocar {}",
                        "Impossible de lire {}",
                        "{} lässt sich nicht abspielen",
                        "No se puede reproducir {}",
                        file_name(path)
                    ),
                }));
                self.engine.clear();
                self.loaded = false;
                self.set_now(None, cx);
                self.paused = true;
            }
        }
        cx.notify();
    }

    /// Device, ReplayGain and equalizer as the settings say.
    fn apply_audio_settings(&mut self, cx: &mut Context<Self>) {
        let Some(settings) = cx
            .try_global::<GlobalSettings>()
            .map(|s| s.0.read(cx).value.clone())
        else {
            return;
        };
        self.engine.set_device(settings.output_device.clone());
        self.engine.set_replaygain(settings.replaygain.engine());
        self.engine.set_match_rate(settings.match_rate);
        // A fade between songs needs one to follow the other in the same stream.
        self.engine
            .set_gapless(settings.gapless || settings.crossfade > 0);
        self.engine
            .set_crossfade(std::time::Duration::from_secs(u64::from(
                settings.crossfade,
            )));
        let mut eq = settings.eq_profile().engine();
        eq.enabled &= !self.eq_bypass;
        self.engine.set_eq(eq);
    }

    pub fn eq_bypassed(&self) -> bool {
        self.eq_bypass
    }

    pub fn toggle_eq_bypass(&mut self, cx: &mut Context<Self>) {
        self.eq_bypass = !self.eq_bypass;
        self.apply_audio_settings(cx);
        cx.notify();
    }

    /// The equalizer or ReplayGain changed: the equalizer follows at once, ReplayGain from the
    /// next track.
    pub fn settings_changed(&mut self, cx: &mut Context<Self>) {
        self.apply_audio_settings(cx);
    }

    /// Tells the engine which track follows, so it can go on without a gap.
    fn queue_gapless(&mut self) {
        // In a jam the next track starts when the jam says, not by itself.
        let next = if self.before_jam.is_some() {
            None
        } else {
            self.queue.peek_after_end().map(Path::to_path_buf)
        };
        if next != self.gapless_next {
            self.engine.set_next(next.clone());
            self.gapless_next = next;
        }
        // The next few Spotify tracks open ahead (key and first bytes), so the next one follows
        // without a gap and skipping a couple in a row still starts at once.
        // Not for the accounts Spotify refuses: every try would wait for the same answer.
        let ahead: Vec<PathBuf> = if crate::spotify::soloist::takes_over() {
            Vec::new()
        } else {
            let (list, position) = self.queue.upcoming();
            list.iter()
                .skip(position + 1)
                .take(PREPARE_AHEAD)
                .filter(|p| lumifi_engine::is_remote(p))
                .map(|p| p.to_path_buf())
                .collect()
        };
        if ahead != self.prepared_ahead {
            self.prepared_ahead = ahead.clone();
            self._prefetch = Some(self.executor.spawn(async move {
                for path in ahead {
                    if crate::spotify::stream::is_ready(&path) {
                        continue;
                    }
                    if let Err(error) = crate::spotify::stream::prepare(&path) {
                        log::info!("cannot open {} ahead: {error:#}", path.display());
                    }
                }
            }));
        }
    }

    /// The music goes on after the album or playlist (as Spotify's autoplay): when it is about to
    /// end, 50 tracks drawn at random join it, liked songs for Spotify, the computer's for files.
    fn top_up(&mut self, cx: &mut Context<Self>) {
        if self.before_jam.is_some()
            || self.queue.repeat != Repeat::Off
            || self.queue.is_empty()
            || self.queue.remaining() > 1
        {
            return;
        }
        let Some(library) = cx
            .try_global::<crate::library::GlobalLibrary>()
            .map(|l| l.0.clone())
        else {
            return;
        };
        // Already looked with this queue and found nothing new (the whole library is in it):
        // do not search again every 50 ms.
        if self.top_up_exhausted == Some(self.queue.len()) {
            return;
        }
        let data = library.read(cx).data();
        let queued = self.queue.paths();
        // Spotify's liked songs join the pool when the queue is Spotify's.
        let liked: Vec<PathBuf> = if self.queue.current().is_some_and(crate::spotify::is_spotify) {
            crate::spotify::catalog()
                .read()
                .map(|c| c.liked_paths())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        // A Spotify queue goes on with liked songs, a computer one with the computer's tracks.
        let local: Vec<&PathBuf> = if liked.is_empty() {
            data.tracks.iter().map(|t| &t.path).collect()
        } else {
            Vec::new()
        };
        let mut pool: Vec<&PathBuf> = local
            .into_iter()
            .chain(liked.iter())
            .filter(|p| !queued.contains(p.as_path()))
            .collect();
        if pool.is_empty() {
            self.top_up_exhausted = Some(self.queue.len());
            return;
        }
        let mut rng = crate::queue::Rng::from_entropy();
        let take = pool.len().min(50);
        for i in 0..take {
            let j = i + rng.below(pool.len() - i);
            pool.swap(i, j);
        }
        let added: Vec<PathBuf> = pool[..take].iter().map(|p| (*p).clone()).collect();
        self.queue.extend(added);
        self.queue_gapless();
        self.save_session();
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let opened = OPENED
            .lock()
            .map(|mut p| std::mem::take(&mut *p))
            .unwrap_or_default();
        if !opened.is_empty() {
            // A skin double-clicked installs; music plays.
            cx.defer(move |cx| {
                if !crate::skin::take_dropped(&opened, cx) {
                    playback(cx).update(cx, |p, cx| p.open_paths(opened, cx));
                }
            });
        }
        if !self.loaded {
            return;
        }
        self.late_cover(cx);
        self.top_up(cx);
        // The engine went on to the next track by itself: follow it.
        let index = self.engine.track_index();
        if index > self.heard_index
            && let Some(heard) = self.engine.current_path()
        {
            self.heard_index = index;
            self.queue.advance_on_end();
            self.gapless_next = None;
            let now = if lumifi_engine::is_remote(&heard) {
                describe_remote(&heard)
            } else {
                Source::open(&heard).ok().map(|source| {
                    describe(&Loaded {
                        path: heard.clone(),
                        info: source.info().clone(),
                        tags: source.tags().clone(),
                        artwork: source.artwork().cloned(),
                    })
                })
            };
            self.set_now(now, cx);
            self.queue_gapless();
            self.save_session();
            cx.notify();
            return;
        }
        if self.before_jam.is_some() && self.engine.is_finished() {
            // The jam decides what comes next.
            if !self.paused {
                self.paused = true;
                cx.notify();
            }
            return;
        }
        if self.engine.is_finished() {
            match self.queue.advance_on_end().map(Path::to_path_buf) {
                Some(next) => self.load(&next, Duration::ZERO, true, cx),
                None => {
                    // End of the queue: back to the first track, paused.
                    self.paused = true;
                    if let Some(first) = self.queue.rewind().map(Path::to_path_buf) {
                        self.load(&first, Duration::ZERO, false, cx);
                    } else {
                        self.engine.clear();
                        self.loaded = false;
                        cx.notify();
                    }
                }
            }
            return;
        }
        if self.paused {
            return;
        }
        // The clock and the bars: every window redraws whole when Playback changes, so only
        // when the shown second changes (four times a second while synced lyrics are on screen).
        let position = self.engine.position();
        let due = if self.fine_clock.get() {
            position.abs_diff(self.notified_position) >= Duration::from_millis(250)
        } else {
            position.as_secs() != self.notified_position.as_secs()
        };
        if due {
            self.notified_position = position;
            cx.notify();
        }
        if position.abs_diff(self.saved_position) >= Duration::from_secs(10) {
            self.save_session();
        }
    }

    // The queue -------------------------------------------------------------------------

    /// The queue in play order, and the position of the playing track in it.
    pub fn upcoming(&self) -> (Vec<PathBuf>, usize) {
        let (list, position) = self.queue.upcoming();
        (list.into_iter().map(Path::to_path_buf).collect(), position)
    }

    pub fn play_queue_position(&mut self, position: usize, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Fixed, cx) {
            return;
        }
        if let Some(path) = self.queue.jump_to(position).map(Path::to_path_buf) {
            self.load(&path, Duration::ZERO, true, cx);
        }
    }

    pub fn remove_from_queue(&mut self, position: usize, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Remove(position), cx) {
            return;
        }
        if self.queue.remove_at(position) {
            self.queue_gapless();
            self.save_session();
            cx.notify();
        }
    }

    /// "Svuota": everything after the playing track goes.
    pub fn clear_upcoming(&mut self, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Fixed, cx) {
            return;
        }
        if self.queue.clear_after() {
            self.queue_gapless();
            self.save_session();
            cx.notify();
        }
    }

    pub fn move_in_queue(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Fixed, cx) {
            return;
        }
        self.queue.move_item(from, to);
        self.queue_gapless();
        self.save_session();
        cx.notify();
    }

    /// A track dragged in the queue and dropped on the row at `target`: it goes just above that
    /// row, where the line under the mouse showed it.
    pub fn drop_in_queue(&mut self, from: usize, target: usize, cx: &mut Context<Self>) {
        let to = if from < target { target - 1 } else { target };
        self.move_in_queue(from, to, cx);
    }

    /// "Riproduci dopo": right after the playing track (or now, if nothing is loaded).
    pub fn play_next(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Add(paths.clone()), cx) {
            return;
        }
        if self.queue.is_empty() {
            self.play_list(paths, 0, cx);
            return;
        }
        self.queue.insert_next(paths);
        self.queue_gapless();
        self.save_session();
        cx.notify();
    }

    /// "Aggiungi alla coda": at the end.
    pub fn add_to_queue(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Add(paths.clone()), cx) {
            return;
        }
        if self.queue.is_empty() {
            self.play_list(paths, 0, cx);
            return;
        }
        self.queue.append(paths);
        self.queue_gapless();
        self.save_session();
        cx.notify();
    }

    // Sessions ----------------------------------------------------------------------------

    /// Saves the queue and position, so the next launch can resume. Cheap: a small JSON file.
    pub fn save_session(&mut self) {
        // The jam's queue is not the user's: the session stays as it was before.
        if self.now.is_none() || self.before_jam.is_some() {
            return;
        }
        let position = self.position();
        self.saved_position = position;
        let session = Session {
            queue: self.queue.state(),
            position_ms: position.as_millis() as u64,
        };
        let path = Paths::session_file();
        let _ = std::fs::create_dir_all(Paths::data_dir());
        if let Ok(bytes) = serde_json::to_vec(&session)
            && let Err(error) = std::fs::write(&path, bytes)
        {
            log::warn!("cannot save the session: {error}");
        }
    }

    /// Reopens the last track, paused where it was.
    pub fn resume_session(&mut self, cx: &mut Context<Self>) {
        let Some(session) = std::fs::read(Paths::session_file())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Session>(&bytes).ok())
        else {
            return;
        };
        if !self.queue.restore(session.queue) {
            return;
        }
        if let Some(path) = self.queue.current().map(Path::to_path_buf)
            && (path.exists() || lumifi_engine::is_remote(&path))
        {
            self.load(&path, Duration::from_millis(session.position_ms), false, cx);
        }
    }

    /// Reopens the current track on the output device now chosen in the settings.
    pub fn reload_output(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.current_path().map(Path::to_path_buf) {
            let position = self.position();
            let play = !self.paused;
            self.load(&path, position, play, cx);
        }
    }

    // Controls ----------------------------------------------------------------------------

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        let shown = self.current_path().map(Path::to_path_buf);
        if crate::jam::steer(crate::jam::Steer::TogglePlay(shown), cx) {
            return;
        }
        if self.controls_remote() {
            let paused = crate::spotify::connect::in_charge().is_some_and(|(_, n)| n.paused);
            let sent = if paused {
                crate::spotify::connect::remote_resume()
            } else {
                crate::spotify::connect::remote_pause()
            };
            if let Err(error) = sent {
                log::warn!("spotify connect: {error:#}");
            }
            self.follow_elsewhere(cx);
            return;
        }
        if self.pending.is_some() {
            // Still opening: it starts, or stays paused, as asked now.
            self.paused = !self.paused;
            cx.notify();
            return;
        }
        if !self.loaded {
            if let Some(path) = self.queue.current().map(Path::to_path_buf) {
                let position = self.position();
                self.load(&path, position, true, cx);
            }
            return;
        }
        if self.paused {
            self.engine.resume();
        } else {
            self.engine.pause();
        }
        self.paused = !self.paused;
        self.save_session();
        cx.notify();
    }

    pub fn next(&mut self, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Next, cx) {
            return;
        }
        if self.controls_remote() {
            let _ = crate::spotify::connect::remote_next();
            return;
        }
        let play = !self.paused;
        if let Some(path) = self.queue.skip_forward().map(Path::to_path_buf) {
            self.load(&path, Duration::ZERO, play, cx);
        }
    }

    pub fn previous(&mut self, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Previous, cx) {
            return;
        }
        if self.controls_remote() {
            let _ = crate::spotify::connect::remote_previous();
            return;
        }
        let play = !self.paused;
        // Like every player: past the first seconds, Previous restarts the track.
        if self.position() > Duration::from_secs(3) {
            if let Some(path) = self.queue.current().map(Path::to_path_buf) {
                self.load(&path, Duration::ZERO, play, cx);
            }
            return;
        }
        if let Some(path) = self.queue.skip_back().map(Path::to_path_buf) {
            self.load(&path, Duration::ZERO, play, cx);
        }
    }

    pub fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Fixed, cx) {
            return;
        }
        let on = !self.queue.is_shuffled();
        if self.controls_remote() {
            let _ = crate::spotify::connect::remote_shuffle(on);
            self.follow_elsewhere(cx);
        }
        self.queue.set_shuffle(on);
        self.queue_gapless();
        cx.notify();
    }

    pub fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Fixed, cx) {
            return;
        }
        self.queue.repeat = self.queue.repeat.next();
        self.queue_gapless();
        cx.notify();
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        // The other device has no mute: its volume goes to zero and back.
        if self.controls_remote() {
            let volume = self.shown_volume();
            let to = if volume > 0.0 {
                self.unmute_to = volume;
                0.0
            } else {
                self.unmute_to.max(0.1)
            };
            self.set_volume(to, cx);
            return;
        }
        self.muted = !self.muted;
        self.apply_volume(cx);
    }

    /// The mouse wheel over a volume: 2% a notch, up for louder. Touchpad scrolling adds up
    /// until it makes a notch (about 40 pixels).
    pub fn wheel_volume(&mut self, delta: gpui::ScrollDelta, cx: &mut Context<Self>) {
        let notches = match delta {
            gpui::ScrollDelta::Lines(lines) => lines.y,
            gpui::ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / 40.0,
        };
        self.wheel += notches;
        let steps = self.wheel.trunc();
        if steps == 0.0 {
            return;
        }
        self.wheel -= steps;
        // From the volume shown: the other device's, when the buttons control it.
        let volume = ((self.shown_volume() * 50.0).round() + steps) / 50.0;
        self.set_volume(volume, cx);
    }

    pub fn set_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        if self.controls_remote() {
            let _ = crate::spotify::connect::remote_volume(volume.clamp(0.0, 1.0));
            self.follow_elsewhere(cx);
            return;
        }
        self.volume = volume.clamp(0.0, 1.0);
        self.muted = false;
        self.apply_volume(cx);
    }

    fn apply_volume(&mut self, cx: &mut Context<Self>) {
        self.engine.set_volume(self.effective_volume());
        cx.notify();
    }

    pub fn seek_to(&mut self, position: Duration, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::Seek(position), cx) {
            return;
        }
        if self.controls_remote() {
            let _ = crate::spotify::connect::remote_seek(position.as_millis() as u64);
            self.follow_elsewhere(cx);
            return;
        }
        let Some(now) = &self.now else {
            return;
        };
        let end = now.duration.unwrap_or(Duration::MAX);
        let position = position.min(end.saturating_sub(Duration::from_millis(200)));
        if !self.loaded {
            let path = now.path.clone();
            // A Spotify track still opening (right after a seek or a skip) keeps playing; one
            // waiting from the last session stays paused.
            let play = self.pending.is_some() && !self.paused;
            self.load(&path, position, play, cx);
            return;
        }
        // Spotify opens the stream again at the new place, in the background.
        if lumifi_engine::is_remote(&now.path) {
            let path = now.path.clone();
            let play = !self.paused;
            self.load(&path, position, play, cx);
            self.notified_position = position;
            return;
        }
        match self.engine.seek(position) {
            Ok(_) => {
                self.heard_index = 0;
                self.gapless_next = None;
                self.queue_gapless();
                self.notified_position = position;
            }
            Err(error) => log::warn!("seek failed: {error}"),
        }
        cx.notify();
    }

    /// Seeks to `fraction` (0 to 1) of the track.
    pub fn seek_fraction(&mut self, fraction: f32, cx: &mut Context<Self>) {
        if crate::jam::steer(crate::jam::Steer::SeekFraction(fraction), cx) {
            return;
        }
        if self.controls_remote() {
            if let Some((_, now)) = crate::spotify::connect::in_charge() {
                let ms = now.duration_ms.max(0) as f32 * fraction.clamp(0.0, 1.0);
                let _ = crate::spotify::connect::remote_seek(ms as u64);
            }
            self.follow_elsewhere(cx);
            return;
        }
        if let Some(total) = self.now.as_ref().and_then(|n| n.duration) {
            self.seek_to(total.mul_f32(fraction.clamp(0.0, 1.0)), cx);
        }
    }

    // Jam ---------------------------------------------------------------------------------

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// The open track has been heard to its end.
    pub fn is_finished(&self) -> bool {
        self.loaded && self.engine.is_finished()
    }

    /// A jam begins: the user's queue is set aside and their music stops.
    pub fn jam_enter(&mut self, cx: &mut Context<Self>) {
        if self.before_jam.is_some() {
            return;
        }
        self.save_session();
        self.before_jam = Some(Session {
            queue: self.queue.state(),
            position_ms: self.position().as_millis() as u64,
        });
        self.jam_run(false, cx);
        self.queue_gapless();
    }

    /// The jam is over: the user's queue comes back, paused where it was.
    pub fn jam_leave(&mut self, cx: &mut Context<Self>) {
        let Some(before) = self.before_jam.take() else {
            return;
        };
        self.pending = None;
        self._pending = None;
        self.engine.clear();
        self.loaded = false;
        self.paused = true;
        self.gapless_next = None;
        // Soloist stops with the jam, and Play starts the user's own queue again.
        if crate::spotify::soloist::takes_over() {
            crate::spotify::soloist::command("pause", serde_json::json!({}));
            crate::spotify::connect::choose(None);
        }
        if self.queue.restore(before.queue)
            && let Some(path) = self.queue.current().map(Path::to_path_buf)
        {
            self.load(&path, Duration::from_millis(before.position_ms), false, cx);
        } else {
            self.queue.replace_at(Vec::new(), 0);
            self.set_now(None, cx);
        }
        cx.notify();
    }

    /// Shows the jam's tracks as the queue: the playing one, then the next ones in order.
    pub fn jam_queue(&mut self, tracks: Vec<PathBuf>, cx: &mut Context<Self>) {
        let order = (0..tracks.len()).collect();
        self.queue.restore(QueueState {
            tracks,
            order,
            position: 0,
            repeat: Repeat::Off,
            shuffle: false,
        });
        self.queue_gapless();
        cx.notify();
    }

    /// The jam's track, opened paused at `position`: the jam starts it when the music there
    /// reaches that point.
    pub fn jam_open(&mut self, path: &Path, position: Duration, cx: &mut Context<Self>) {
        self.load(path, position, false, cx);
    }

    /// The jam's track when Soloist plays it: shown here, not opened.
    pub fn jam_show(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.pending = None;
        self._pending = None;
        self.engine.clear();
        self.loaded = false;
        self.paused = true;
        self.parked = None;
        self.error = None;
        self.set_now(describe_remote(path), cx);
        cx.notify();
    }

    /// Plays a hair faster or slower, so the jam stays in step (see `Engine::set_nudge`).
    pub fn jam_nudge(&self, millionths: i32) {
        self.engine.set_nudge(millionths);
    }

    /// Starts or stops the sound right now, for the jam (the buttons go to the jam instead).
    pub fn jam_run(&mut self, run: bool, cx: &mut Context<Self>) {
        if !self.loaded || self.paused != run {
            return;
        }
        if run {
            self.engine.resume();
        } else {
            self.engine.pause();
        }
        self.paused = !run;
        cx.notify();
    }

    pub fn seek_by(&mut self, seconds: i64, cx: &mut Context<Self>) {
        let now = self.position();
        let target = if seconds >= 0 {
            now + Duration::from_secs(seconds as u64)
        } else {
            now.saturating_sub(Duration::from_secs(seconds.unsigned_abs()))
        };
        self.seek_to(target, cx);
    }
}

/// Amplitude for a slider position: a cube, so the slider moves evenly to the ear.
pub fn perceptual_gain(volume: f32) -> f32 {
    volume.clamp(0.0, 1.0).powi(3)
}

/// Builds the title, subtitle and cover from the tags, falling back to the file name.
fn describe(loaded: &Loaded) -> NowPlaying {
    let path = loaded.path.as_path();
    let tags = &loaded.tags;
    let title = tags
        .title
        .clone()
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| file_stem(path));
    let subtitle = match (&tags.artist, &tags.album) {
        (Some(artist), Some(album)) => format!("{artist} · {album}"),
        (Some(artist), None) => artist.clone(),
        (None, Some(album)) => album.clone(),
        (None, None) => path
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    NowPlaying {
        path: path.to_path_buf(),
        title: title.into(),
        artist: tags.artist.clone().map(Into::into),
        album: tags.album.clone().map(Into::into),
        lyrics: tags.lyrics.clone(),
        subtitle: subtitle.into(),
        cover: loaded.artwork.as_ref().and_then(cover_image),
        sharp: true,
        duration: loaded.info.duration(),
        quality: quality(&loaded.info).into(),
    }
}

/// A short description of the file's format: "FLAC · 24/96", "MP3 · 44,1 kHz".
fn quality(info: &lumifi_engine::TrackInfo) -> String {
    if let Some(kbps) = info.codec.strip_prefix("spotify-") {
        return format!("Spotify · {kbps} kbps");
    }
    let codec = info.codec.to_uppercase();
    let khz = info.sample_rate as f32 / 1000.0;
    let rate = if khz.fract() == 0.0 {
        format!("{khz:.0}")
    } else {
        format!("{khz:.1}").replace('.', ",")
    };
    match info.bits_per_sample {
        Some(bits) => format!("{codec} · {bits}/{rate}"),
        None => format!("{codec} · {rate} kHz"),
    }
}

/// Longest side of the playing track's cover. Embedded covers are often 3000 pixels, 36 MB
/// once decoded; the biggest place LumiFi shows one is 380 points (760 pixels on a 2× screen).
const COVER_SIZE: u32 = 800;

pub fn cover_image(artwork: &Artwork) -> Option<Arc<Image>> {
    let data = &artwork.data;
    let format = image_format(artwork.media_type.as_deref(), data)?;
    if let Ok(decoded) = image::load_from_memory(data)
        && (decoded.width() > COVER_SIZE || decoded.height() > COVER_SIZE)
    {
        let small = decoded.thumbnail(COVER_SIZE, COVER_SIZE).to_rgb8();
        let mut encoded = Vec::new();
        if image::codecs::jpeg::JpegEncoder::new_with_quality(
            std::io::Cursor::new(&mut encoded),
            90,
        )
        .encode_image(&small)
        .is_ok()
        {
            return Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, encoded)));
        }
    }
    Some(Arc::new(Image::from_bytes(format, data.clone())))
}

/// Recognises an image by its MIME type or, failing that, by its first bytes.
pub fn image_format(media_type: Option<&str>, data: &[u8]) -> Option<ImageFormat> {
    Some(match media_type {
        Some("image/png") => ImageFormat::Png,
        Some("image/jpeg" | "image/jpg") => ImageFormat::Jpeg,
        Some("image/webp") => ImageFormat::Webp,
        Some("image/gif") => ImageFormat::Gif,
        Some("image/bmp") => ImageFormat::Bmp,
        _ if data.starts_with(&[0x89, b'P', b'N', b'G']) => ImageFormat::Png,
        _ if data.starts_with(&[0xFF, 0xD8]) => ImageFormat::Jpeg,
        _ if data.len() > 12 && &data[8..12] == b"WEBP" => ImageFormat::Webp,
        _ => return None,
    })
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What the windows show for a Spotify track while it opens (and after a gapless switch), from
/// what the library knows about it.
fn describe_remote(path: &Path) -> Option<NowPlaying> {
    let d = crate::spotify::describe_large(path)?;
    let cover = d
        .cover
        .as_ref()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|data| {
            cover_image(&Artwork {
                media_type: Some("image/jpeg".into()),
                data,
            })
        });
    let subtitle = match (d.artist.is_empty(), d.album.is_empty()) {
        (false, false) => format!("{} · {}", d.artist, d.album),
        (false, true) => d.artist.to_string(),
        _ => d.album.to_string(),
    };
    Some(NowPlaying {
        path: path.to_path_buf(),
        title: d.title,
        artist: (!d.artist.is_empty()).then_some(d.artist),
        album: (!d.album.is_empty()).then_some(d.album),
        lyrics: None,
        subtitle: subtitle.into(),
        cover,
        sharp: d.sharp,
        duration: d.duration,
        quality: crate::i18n::t("Spotify").into(),
    })
}

/// The big cover of a Spotify track is on disk.
fn has_large_cover(path: &Path) -> bool {
    crate::spotify::describe_large(path).is_some_and(|d| d.sharp)
}
