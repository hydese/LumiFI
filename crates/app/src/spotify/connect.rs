//! Spotify Connect, both ways.
//!
//! LumiFi shows up as a device in the Spotify apps (phone, other computers): from there it can be
//! started, paused, skipped and sent playback. And LumiFi lists the account's other devices
//! (phone, speakers, TV, the Spotify app) and plays on them: it hands playback over and sends
//! them play, pause, skip, seek and volume.
//!
//! A worker on the Spotify runtime talks to Spotify's "dealer" (a websocket that brings the
//! commands and the list of devices) and to the connect-state service (where the device says what
//! it is playing). The app's side reads what arrived with `take_events` and says what LumiFi is
//! playing with `publish`. The messages and fields follow librespot (librespot-connect, MIT) and
//! Sonora's notes (github.com/sonorahq/sonora, GPL-3.0-or-later).

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::anyhow;
use futures_util::StreamExt;
use librespot_core::Session;
use librespot_core::dealer::manager::Reply;
use librespot_core::dealer::protocol::{Command, Message, Request};
use librespot_protocol::connect::{
    Capabilities, Cluster, ClusterUpdate, Device, DeviceInfo, MemberType, PutStateReason,
    PutStateRequest, SetVolumeCommand,
};
use librespot_protocol::context::Context;
use librespot_protocol::devices::DeviceType;
use librespot_protocol::player::{ContextPlayerOptions, PlayerState, ProvidedTrack};
use protobuf::{EnumOrUnknown, Message as _, MessageField};
use tokio::sync::mpsc;

use super::{core, internal, soloist, track_path};

const NAME: &str = "LumiFi";
const VOLUME_STEPS: i32 = 64;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// What kind of device it is, for its icon and name in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Computer,
    Phone,
    Speaker,
    Tv,
    Other,
}

impl Kind {
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Computer => "computer",
            Kind::Phone => "phone",
            Kind::Speaker => "speaker",
            Kind::Tv => "tv",
            Kind::Other => "devices",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Remote {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// 0 to 1.
    pub volume: f32,
    /// The Spotify app (on a computer or a phone): what blocked accounts can play through.
    pub is_spotify_app: bool,
}

/// What another device is playing.
#[derive(Debug, Clone, Default)]
pub struct RemoteNow {
    pub device: String,
    pub track: Option<String>,
    pub paused: bool,
    pub position_ms: i64,
    pub at_ms: i64,
    pub duration_ms: i64,
    pub shuffle: bool,
    /// Playing, but still buffering: the position waits.
    pub waiting: bool,
}

impl RemoteNow {
    /// Paused or going on from where it is now.
    fn set_paused(&mut self, paused: bool) {
        self.position_ms = self.position_now_ms();
        self.at_ms = now_ms();
        self.paused = paused;
    }

    pub fn position_now_ms(&self) -> i64 {
        if self.paused || self.waiting {
            self.position_ms
        } else if self.duration_ms <= 0 {
            self.position_ms + now_ms() - self.at_ms
        } else {
            (self.position_ms + now_ms() - self.at_ms).min(self.duration_ms.max(0))
        }
    }
}

/// What a device asked LumiFi to do.
#[derive(Debug, Clone)]
pub enum Event {
    Play {
        paths: Vec<PathBuf>,
        start: usize,
        position_ms: u32,
        paused: bool,
        shuffle: Option<bool>,
    },
    Pause,
    Resume,
    Next,
    Previous,
    Seek(u32),
    Shuffle(bool),
    Repeat {
        context: bool,
        track: bool,
    },
    Queue(PathBuf),
    Volume(f32),
    /// Another device started playing: LumiFi stops.
    TookOver,
}

/// What LumiFi is playing, as it tells Spotify.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mine {
    /// LumiFi is the device playing (a Spotify track is loaded).
    pub active: bool,
    pub track: Option<String>,
    pub next: Vec<String>,
    pub paused: bool,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub shuffle: bool,
    pub repeat_context: bool,
    pub repeat_track: bool,
    /// 0 to 1.
    pub volume: f32,
}

#[derive(Default)]
struct Shared {
    /// The worker is running for this session id.
    session: Option<String>,
    online: bool,
    me: String,
    devices: Vec<Remote>,
    active: Option<String>,
    remote: Option<RemoteNow>,
    /// The device the user sent the music to from LumiFi.
    chosen: Option<String>,
    events: Vec<Event>,
    out: Option<mpsc::UnboundedSender<Out>>,
    /// The worker ended by itself: not again before this moment.
    retry_at: Option<Instant>,
    asked: Asked,
}

/// What LumiFi just asked of the device in charge. It shows at once; until the device has done
/// it (a second or two, through Spotify's servers), what Spotify says is old news.
#[derive(Default)]
struct Asked {
    paused: Option<(bool, Instant)>,
    shuffle: Option<(bool, Instant)>,
    /// The position asked, and when (milliseconds since 1970).
    seek: Option<(i64, i64)>,
    volume: Option<(String, f32, Instant)>,
}

/// How long LumiFi waits for the device before believing Spotify again.
const ASKED_FOR: Duration = Duration::from_secs(4);

impl Asked {
    /// Puts what was asked over what Spotify says, until the two agree or it is too late.
    fn over(&mut self, devices: &mut [Remote], remote: Option<&mut RemoteNow>) {
        let fresh = |at: Instant| at.elapsed() < ASKED_FOR;
        if let Some((id, volume, at)) = self.volume.take()
            && fresh(at)
            && let Some(d) = devices.iter_mut().find(|d| d.id == id)
            && (d.volume - volume).abs() > 0.01
        {
            d.volume = volume;
            self.volume = Some((id, volume, at));
        }
        let Some(remote) = remote else {
            return;
        };
        if let Some((paused, at)) = self.paused.take()
            && fresh(at)
            && remote.paused != paused
        {
            remote.set_paused(paused);
            self.paused = Some((paused, at));
        }
        if let Some((shuffle, at)) = self.shuffle.take()
            && fresh(at)
            && remote.shuffle != shuffle
        {
            remote.shuffle = shuffle;
            self.shuffle = Some((shuffle, at));
        }
        if let Some((ms, at)) = self.seek.take()
            && now_ms() - at < ASKED_FOR.as_millis() as i64
        {
            let expected = if remote.paused {
                ms
            } else {
                ms + now_ms() - at
            };
            if (remote.position_now_ms() - expected).abs() > 1500 {
                remote.position_ms = ms;
                remote.at_ms = at;
                self.seek = Some((ms, at));
            }
        }
    }
}

static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(Mutex::default);

enum Out {
    Publish(Mine),
    /// A player command (JSON) to another device.
    Command {
        to: String,
        command: serde_json::Value,
    },
    Transfer {
        from: String,
        to: String,
    },
    Volume {
        to: String,
        volume: f32,
    },
}

fn shared() -> std::sync::MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

fn push(event: Event) {
    shared().events.push(event);
    super::changed();
}

fn send(out: Out) -> anyhow::Result<()> {
    let sender = shared()
        .out
        .clone()
        .ok_or_else(|| anyhow!("Spotify Connect non è collegato"))?;
    sender
        .send(out)
        .map_err(|_| anyhow!("Spotify Connect non è collegato"))
}

// The app's side -------------------------------------------------------------------------------

/// Starts the worker for the current session if it isn't running yet.
pub fn ensure_running() {
    let Some(session) = core::current() else {
        return;
    };
    let id = session.session_id();
    {
        let mut s = shared();
        if s.session.as_deref() == Some(&id) || s.retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        s.session = Some(id.clone());
        s.me = session.device_id().to_owned();
    }
    let (tx, rx) = mpsc::unbounded_channel();
    shared().out = Some(tx);
    core::runtime().spawn(async move {
        if let Err(error) = worker(&session, rx).await {
            log::warn!("spotify connect: {error:#}");
        }
        // Otherwise its line stays open, and LumiFi would hear every command twice.
        session.dealer().close().await;
        let mut s = shared();
        if s.session.as_deref() == Some(&id) {
            s.session = None;
            s.retry_at = Some(Instant::now() + Duration::from_secs(5));
            s.online = false;
            s.out = None;
            s.devices.clear();
            s.active = None;
            s.remote = None;
        }
    });
}

pub fn take_events() -> Vec<Event> {
    std::mem::take(&mut shared().events)
}

pub fn publish(mine: Mine) {
    let _ = send(Out::Publish(mine));
}

pub fn online() -> bool {
    shared().online
}

/// The account's other devices.
pub fn devices() -> Vec<Remote> {
    shared().devices.clone()
}

/// Soloist, when it has the account's music and its own line is open: what it says itself is
/// newer and more exact than what comes back from Spotify's servers.
fn soloist_now() -> Option<(Remote, RemoteNow)> {
    let live = soloist::live().filter(|l| l.active)?;
    let mut device = soloist::device()?;
    device.volume = live.volume;
    let now = RemoteNow {
        device: device.id.clone(),
        track: live.track,
        paused: live.paused,
        position_ms: live.position_ms,
        at_ms: live.at_ms,
        duration_ms: live.duration_ms,
        shuffle: live.shuffle,
        waiting: !live.moving,
    };
    Some((device, now))
}

/// Sends a button straight to Soloist, when it is the device in charge.
fn to_soloist(name: &str, fields: serde_json::Value) -> bool {
    let ours = soloist_now()
        .is_some_and(|(mine, _)| in_charge().is_some_and(|(device, _)| device.id == mine.id));
    ours && soloist::command(name, fields)
}

/// The device LumiFi's buttons go to, even when it is paused.
pub fn choose(device: Option<&str>) {
    shared().chosen = device.map(str::to_owned);
}

/// The device playing now, if it isn't LumiFi.
pub fn remote_now() -> Option<(Remote, RemoteNow)> {
    if let Some(now) = soloist_now() {
        return Some(now);
    }
    let s = shared();
    let now = s.remote.clone()?;
    let device = s.devices.iter().find(|d| d.id == now.device)?.clone();
    Some((device, now))
}

/// The device LumiFi's buttons control: another device that is playing, or the one the user
/// sent the music to. A device that is only paused somewhere (the phone from yesterday) does not
/// take LumiFi's buttons.
pub fn in_charge() -> Option<(Remote, RemoteNow)> {
    let (device, now) = remote_now()?;
    let chosen = shared().chosen.as_deref() == Some(device.id.as_str());
    (!now.paused || chosen).then_some((device, now))
}

/// Moves playback to another device (or here, with `None`).
pub fn transfer_to(target: Option<&str>) -> anyhow::Result<()> {
    let (me, active) = {
        let s = shared();
        (s.me.clone(), s.active.clone())
    };
    let to = target.map(str::to_owned).unwrap_or_else(|| me.clone());
    shared().chosen = target.map(str::to_owned);
    let from = active.unwrap_or_else(|| me.clone());
    if from == to {
        return Ok(());
    }
    send(Out::Transfer { from, to })
}

fn command(endpoint: &str, extra: serde_json::Value) -> serde_json::Value {
    let mut command = serde_json::json!({
        "endpoint": endpoint,
        "logging_params": {},
        "options": {
            "override_restrictions": false,
            "only_for_local_device": false,
            "system_initiated": false,
        },
    });
    if let (Some(command), Some(extra)) = (command.as_object_mut(), extra.as_object()) {
        for (k, v) in extra {
            command.insert(k.clone(), v.clone());
        }
    }
    command
}

fn to_remote(command: serde_json::Value) -> anyhow::Result<()> {
    let to = in_charge()
        .map(|(d, _)| d.id)
        .ok_or_else(|| anyhow!("nessun dispositivo sta suonando"))?;
    send(Out::Command { to, command })
}

/// Shows at once what was asked of the device in charge (see `Asked`).
fn show_asked(change: impl FnOnce(&mut Asked, &mut RemoteNow)) {
    {
        let mut s = shared();
        let s = &mut *s;
        if let Some(remote) = s.remote.as_mut() {
            change(&mut s.asked, remote);
        }
    }
    super::changed();
}

pub fn remote_pause() -> anyhow::Result<()> {
    if to_soloist("pause", serde_json::json!({})) {
        soloist::expect(|live| {
            if live.moving {
                live.position_ms += now_ms() - live.at_ms;
            }
            live.paused = true;
            live.moving = false;
        });
        return Ok(());
    }
    to_remote(command("pause", serde_json::json!({})))?;
    show_asked(|asked, remote| {
        remote.set_paused(true);
        asked.paused = Some((true, Instant::now()));
    });
    Ok(())
}

pub fn remote_resume() -> anyhow::Result<()> {
    if to_soloist("play", serde_json::json!({})) {
        soloist::expect(|live| live.paused = false);
        return Ok(());
    }
    to_remote(command("resume", serde_json::json!({})))?;
    show_asked(|asked, remote| {
        remote.set_paused(false);
        asked.paused = Some((false, Instant::now()));
    });
    Ok(())
}

pub fn remote_next() -> anyhow::Result<()> {
    if to_soloist("skip_next", serde_json::json!({})) {
        return Ok(());
    }
    to_remote(command("skip_next", serde_json::json!({})))
}

pub fn remote_previous() -> anyhow::Result<()> {
    if to_soloist("skip_prev", serde_json::json!({})) {
        return Ok(());
    }
    to_remote(command("skip_prev", serde_json::json!({})))
}

pub fn remote_seek(ms: u64) -> anyhow::Result<()> {
    if to_soloist("seek", serde_json::json!({ "position_ms": ms })) {
        soloist::expect(|live| {
            live.position_ms = ms as i64;
            live.at_ms = now_ms();
        });
        return Ok(());
    }
    to_remote(command("seek_to", serde_json::json!({ "value": ms })))?;
    show_asked(|asked, remote| {
        let at = now_ms();
        remote.position_ms = ms as i64;
        remote.at_ms = at;
        asked.seek = Some((ms as i64, at));
    });
    Ok(())
}

pub fn remote_shuffle(on: bool) -> anyhow::Result<()> {
    if to_soloist("set_shuffle", serde_json::json!({ "enabled": on })) {
        soloist::expect(|live| live.shuffle = on);
        return Ok(());
    }
    to_remote(command(
        "set_shuffling_context",
        serde_json::json!({ "value": on }),
    ))?;
    show_asked(|asked, remote| {
        remote.shuffle = on;
        asked.shuffle = Some((on, Instant::now()));
    });
    Ok(())
}

pub fn remote_volume(volume: f32) -> anyhow::Result<()> {
    let percent = (volume.clamp(0., 1.) * 100.).round() as i64;
    if to_soloist("set_volume", serde_json::json!({ "volume": percent })) {
        soloist::expect(|live| live.volume = percent as f32 / 100.);
        return Ok(());
    }
    let to = in_charge()
        .map(|(d, _)| d.id)
        .ok_or_else(|| anyhow!("nessun dispositivo sta suonando"))?;
    {
        let mut s = shared();
        if let Some(d) = s.devices.iter_mut().find(|d| d.id == to) {
            d.volume = volume;
        }
        s.asked.volume = Some((to.clone(), volume, Instant::now()));
    }
    super::changed();
    send(Out::Volume { to, volume })
}

/// Plays tracks on a device: a list of Spotify tracks, from `start`.
pub fn remote_play(
    to: &str,
    tracks: &[String],
    start: usize,
    position_ms: u64,
) -> anyhow::Result<()> {
    let start = start.min(tracks.len().saturating_sub(1));
    let first = tracks
        .get(start)
        .ok_or_else(|| anyhow!("niente da suonare"))?;
    let uri = format!("spotify:track:{first}");
    let pages: Vec<serde_json::Value> = tracks
        .iter()
        .map(|t| serde_json::json!({ "uri": format!("spotify:track:{t}") }))
        .collect();
    let mut play = command(
        "play",
        serde_json::json!({
            "context": {
                "uri": uri,
                "url": format!("context://{uri}"),
                "metadata": {},
                "pages": [{ "tracks": pages }],
            },
            "play_origin": { "feature_identifier": "lumifi", "feature_version": env!("CARGO_PKG_VERSION") },
        }),
    );
    // A single track: its own context, which every Spotify app knows how to play.
    if tracks.len() == 1 {
        play["context"] =
            serde_json::json!({ "uri": uri, "url": format!("context://{uri}"), "metadata": {} });
    }
    let options = play["options"].take();
    play["play_options"] = options;
    play["options"] = serde_json::json!({
        "skip_to": { "track_uri": uri, "track_index": start },
        "seek_to": position_ms,
        "initially_paused": false,
    });
    shared().chosen = Some(to.to_owned());
    send(Out::Command {
        to: to.to_owned(),
        command: play,
    })
}

// The worker -----------------------------------------------------------------------------------

fn device_info(session: &Session, volume: f32) -> DeviceInfo {
    DeviceInfo {
        can_play: true,
        volume: (volume.clamp(0., 1.) * 65535.) as u32,
        name: NAME.to_owned(),
        device_id: session.device_id().to_owned(),
        device_type: EnumOrUnknown::new(DeviceType::COMPUTER),
        device_software_version: env!("CARGO_PKG_VERSION").to_owned(),
        spirc_version: "3.2.6".to_owned(),
        client_id: session.client_id(),
        capabilities: MessageField::some(Capabilities {
            can_be_player: true,
            gaia_eq_connect_id: true,
            supports_logout: false,
            is_observable: true,
            volume_steps: VOLUME_STEPS,
            supported_types: vec!["audio/track".into()],
            command_acks: true,
            is_controllable: true,
            supports_transfer_command: true,
            supports_command_request: true,
            supports_set_options_command: true,
            needs_full_player_state: false,
            supports_gzip_pushes: true,
            supports_playlist_v2: true,
            ..Default::default()
        }),
        ..Default::default()
    }
}

struct State {
    mine: Mine,
    session_id: String,
    playback_id: String,
    started_at: u64,
    last_command: Option<(u32, String)>,
}

fn random_hex() -> String {
    let mut rng = crate::queue::Rng::from_entropy();
    format!("{:016x}{:016x}", rng.next_u64(), rng.next_u64())
}

fn player_state(state: &State) -> PlayerState {
    let mine = &state.mine;
    let Some(track) = mine.track.as_ref().filter(|_| mine.active) else {
        return PlayerState {
            is_system_initiated: true,
            playback_speed: 1.0,
            ..Default::default()
        };
    };
    let provided = |id: &str, provider: &str| ProvidedTrack {
        uri: format!("spotify:track:{id}"),
        provider: provider.to_owned(),
        ..Default::default()
    };
    PlayerState {
        timestamp: now_ms(),
        context_uri: format!("spotify:track:{track}"),
        context_url: format!("context://spotify:track:{track}"),
        track: MessageField::some(provided(track, "context")),
        next_tracks: mine
            .next
            .iter()
            .take(20)
            .map(|t| provided(t, "context"))
            .collect(),
        playback_id: state.playback_id.clone(),
        session_id: state.session_id.clone(),
        playback_speed: if mine.paused { 0.0 } else { 1.0 },
        position_as_of_timestamp: mine.position_ms,
        position: 0,
        duration: mine.duration_ms,
        is_playing: true,
        is_paused: mine.paused,
        is_buffering: false,
        options: MessageField::some(ContextPlayerOptions {
            shuffling_context: mine.shuffle,
            repeating_context: mine.repeat_context,
            repeating_track: mine.repeat_track,
            ..Default::default()
        }),
        ..Default::default()
    }
}

async fn put(
    session: &Session,
    state: &State,
    reason: PutStateReason,
) -> anyhow::Result<Option<Cluster>> {
    let now = now_ms() as u64;
    let request = PutStateRequest {
        member_type: EnumOrUnknown::new(MemberType::CONNECT_STATE),
        device: MessageField::some(Device {
            device_info: MessageField::some(device_info(session, state.mine.volume)),
            player_state: MessageField::some(player_state(state)),
            ..Default::default()
        }),
        is_active: state.mine.active,
        put_state_reason: EnumOrUnknown::new(reason),
        client_side_timestamp: now,
        started_playing_at: if state.mine.active {
            state.started_at
        } else {
            0
        },
        has_been_playing_for_ms: if state.mine.active {
            now.saturating_sub(state.started_at)
        } else {
            0
        },
        last_command_message_id: state.last_command.as_ref().map(|c| c.0).unwrap_or(0),
        last_command_sent_by_device_id: state
            .last_command
            .as_ref()
            .map(|c| c.1.clone())
            .unwrap_or_default(),
        ..Default::default()
    };
    let bytes = session
        .spclient()
        .put_connect_state_request(&request)
        .await?;
    Ok(Cluster::parse_from_bytes(&bytes).ok())
}

fn kind_of(info: &DeviceInfo) -> Kind {
    match info.device_type.enum_value_or_default() {
        DeviceType::COMPUTER | DeviceType::CHROMEBOOK => Kind::Computer,
        DeviceType::SMARTPHONE | DeviceType::TABLET | DeviceType::SMARTWATCH => Kind::Phone,
        DeviceType::SPEAKER
        | DeviceType::AVR
        | DeviceType::AUDIO_DONGLE
        | DeviceType::CAST_AUDIO => Kind::Speaker,
        DeviceType::TV | DeviceType::STB | DeviceType::CAST_VIDEO | DeviceType::GAME_CONSOLE => {
            Kind::Tv
        }
        _ => Kind::Other,
    }
}

/// Takes in the list of devices and who is playing. Returns true when another device took over
/// from LumiFi.
fn apply_cluster(cluster: &Cluster, me: &str, we_were_active: bool) -> bool {
    let mut devices: Vec<Remote> = cluster
        .device
        .iter()
        .filter(|(id, info)| {
            id.as_str() != me
                && !info.capabilities.as_ref().is_some_and(|c| c.hidden)
                && !info.name.is_empty()
        })
        .map(|(id, info)| Remote {
            id: id.clone(),
            name: info.name.clone(),
            kind: kind_of(info),
            volume: info.volume as f32 / 65535.,
            is_spotify_app: matches!(kind_of(info), Kind::Computer | Kind::Phone),
        })
        .collect();
    devices.sort_by_key(|a| a.name.to_lowercase());
    let active = (!cluster.active_device_id.is_empty()).then(|| cluster.active_device_id.clone());
    let remote = active
        .as_ref()
        .filter(|a| a.as_str() != me)
        .and_then(|device| {
            let state = cluster.player_state.as_ref()?;
            Some(RemoteNow {
                device: device.clone(),
                track: state
                    .track
                    .as_ref()
                    .and_then(|t| t.uri.strip_prefix("spotify:track:"))
                    .map(str::to_owned),
                paused: state.is_paused || !state.is_playing,
                position_ms: state.position_as_of_timestamp,
                at_ms: if state.timestamp > 0 {
                    state.timestamp
                } else {
                    now_ms()
                },
                duration_ms: state.duration,
                shuffle: state.options.as_ref().is_some_and(|o| o.shuffling_context),
                waiting: false,
            })
        });
    let mut remote = remote;
    let took_over = we_were_active && remote.as_ref().is_some_and(|r| !r.paused);
    {
        let mut s = shared();
        s.asked.over(&mut devices, remote.as_mut());
        s.devices = devices;
        s.active = active;
        s.remote = remote;
    }
    super::changed();
    took_over
}

/// The tracks of a context (a playlist, an album, liked songs…), from what came with the command
/// or from Spotify.
async fn context_tracks(session: &Session, context: &Context) -> Vec<String> {
    let from = |context: &Context| -> Vec<String> {
        context
            .pages
            .iter()
            .flat_map(|p| p.tracks.iter())
            .filter_map(|t| t.uri.as_deref())
            .filter_map(|u| u.strip_prefix("spotify:track:"))
            .map(str::to_owned)
            .collect()
    };
    let mut tracks = from(context);
    let uri = context.uri.clone().unwrap_or_default();
    if tracks.is_empty() && !uri.is_empty() {
        if let Some(id) = uri.strip_prefix("spotify:track:") {
            tracks.push(id.to_owned());
        } else if let Ok(resolved) = session.spclient().get_context(&uri).await {
            tracks = from(&resolved);
        }
    }
    tracks
}

async fn play_event(
    session: &Session,
    tracks: Vec<String>,
    current: Option<String>,
    index: Option<usize>,
    position_ms: u32,
    paused: bool,
    shuffle: Option<bool>,
) -> anyhow::Result<()> {
    let mut tracks = tracks;
    if tracks.is_empty()
        && let Some(current) = &current
    {
        tracks.push(current.clone());
    }
    if tracks.is_empty() {
        anyhow::bail!("niente da suonare");
    }
    let start = current
        .as_ref()
        .and_then(|c| tracks.iter().position(|t| t == c))
        .or(index)
        .unwrap_or(0)
        .min(tracks.len() - 1);
    // What the first tracks are, before they show; the others (a few hundred at most) while the
    // music already plays.
    let from = start.saturating_sub(5);
    let first: Vec<String> = tracks.iter().skip(from).take(40).cloned().collect();
    if let Err(error) = internal::learn_tracks(session, &first).await {
        log::warn!("spotify connect: tracks: {error:#}");
    }
    // Played from here now: LumiFi's buttons are no longer for the device chosen before.
    shared().chosen = None;
    push(Event::Play {
        paths: tracks.iter().map(|t| track_path(t)).collect(),
        start,
        position_ms,
        paused,
        shuffle,
    });
    let rest: Vec<String> = tracks.into_iter().take(500).collect();
    let session = session.clone();
    tokio::spawn(async move {
        if let Err(error) = internal::learn_tracks(&session, &rest).await {
            log::warn!("spotify connect: tracks: {error:#}");
        }
    });
    Ok(())
}

async fn handle(session: &Session, request: Request) -> anyhow::Result<()> {
    log::info!(
        "spotify connect: {} from {}",
        request.command,
        request.sent_by_device_id
    );
    match request.command {
        Command::Play(play) => {
            let tracks = context_tracks(session, &play.context).await;
            let skip = play.options.skip_to.as_ref();
            let current = skip
                .and_then(|s| s.track_uri.as_deref())
                .and_then(|u| u.strip_prefix("spotify:track:"))
                .map(str::to_owned);
            let index = skip.and_then(|s| s.track_index).map(|i| i as usize);
            let shuffle = play
                .options
                .player_options_override
                .as_ref()
                .and_then(|o| o.shuffling_context);
            play_event(
                session,
                tracks,
                current,
                index,
                play.options.seek_to.unwrap_or(0),
                play.options.initially_paused.unwrap_or(false),
                shuffle,
            )
            .await?;
        }
        Command::Transfer(transfer) => {
            let state = transfer
                .data
                .ok_or_else(|| anyhow!("passaggio senza stato"))?;
            let playback = state.playback.as_ref();
            let current = playback
                .and_then(|p| p.current_track.as_ref())
                .and_then(|t| t.uri.as_deref())
                .and_then(|u| u.strip_prefix("spotify:track:"))
                .map(str::to_owned);
            let paused = playback.and_then(|p| p.is_paused).unwrap_or(false);
            let mut position = playback
                .and_then(|p| p.position_as_of_timestamp)
                .unwrap_or(0)
                .max(0) as i64;
            if !paused && let Some(at) = playback.and_then(|p| p.timestamp) {
                position += (now_ms() - at).max(0);
            }
            let tracks = match state
                .current_session
                .as_ref()
                .and_then(|s| s.context.as_ref())
            {
                Some(context) => context_tracks(session, context).await,
                None => Vec::new(),
            };
            let shuffle = state.options.as_ref().and_then(|o| o.shuffling_context);
            play_event(
                session,
                tracks,
                current,
                None,
                position as u32,
                paused,
                shuffle,
            )
            .await?;
        }
        Command::Pause(_) => push(Event::Pause),
        Command::Resume(_) => push(Event::Resume),
        Command::SkipNext(_) => push(Event::Next),
        Command::SkipPrev(_) => push(Event::Previous),
        Command::SeekTo(seek) => push(Event::Seek(seek.value)),
        Command::SetShufflingContext(value) => push(Event::Shuffle(value.value)),
        Command::SetRepeatingContext(value) => push(Event::Repeat {
            context: value.value,
            track: false,
        }),
        Command::SetRepeatingTrack(value) => push(Event::Repeat {
            context: false,
            track: value.value,
        }),
        Command::SetOptions(options) => {
            if let Some(shuffle) = options.shuffling_context {
                push(Event::Shuffle(shuffle));
            }
            if options.repeating_context.is_some() || options.repeating_track.is_some() {
                push(Event::Repeat {
                    context: options.repeating_context.unwrap_or(false),
                    track: options.repeating_track.unwrap_or(false),
                });
            }
        }
        Command::AddToQueue(add) => {
            if let Some(id) = add.track.uri.strip_prefix("spotify:track:") {
                let _ = internal::learn_tracks(session, &[id.to_owned()]).await;
                push(Event::Queue(track_path(id)));
            }
        }
        other => log::info!("spotify connect: ignored {other}"),
    }
    Ok(())
}

async fn send_command(
    session: &Session,
    from: &str,
    to: &str,
    command: serde_json::Value,
) -> anyhow::Result<()> {
    let body = serde_json::to_vec(&serde_json::json!({
        "command": command,
        "connection_type": "wlan",
        "intent_id": random_hex(),
    }))?;
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "Content-Type",
        http::HeaderValue::from_static("application/json"),
    );
    if let Ok(id) = http::HeaderValue::from_str(&session.connection_id()) {
        headers.insert("x-spotify-connection-id", id);
    }
    session
        .spclient()
        .request(
            &http::Method::POST,
            &format!("/connect-state/v1/player/command/from/{from}/to/{to}"),
            Some(headers),
            Some(&body),
        )
        .await?;
    Ok(())
}

async fn send_volume(session: &Session, from: &str, to: &str, volume: f32) -> anyhow::Result<()> {
    let body = SetVolumeCommand {
        volume: (volume.clamp(0., 1.) * 65535.) as i32,
        ..Default::default()
    }
    .write_to_bytes()?;
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "Content-Type",
        http::HeaderValue::from_static("application/x-protobuf"),
    );
    if let Ok(id) = http::HeaderValue::from_str(&session.connection_id()) {
        headers.insert("x-spotify-connection-id", id);
    }
    session
        .spclient()
        .request(
            &http::Method::PUT,
            &format!("/connect-state/v1/connect/volume/from/{from}/to/{to}"),
            Some(headers),
            Some(&body),
        )
        .await?;
    Ok(())
}

async fn send_transfer(session: &Session, from: &str, to: &str) -> anyhow::Result<()> {
    let body = serde_json::to_vec(&serde_json::json!({
        "transfer_options": { "restore_paused": "restore" }
    }))?;
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "Content-Type",
        http::HeaderValue::from_static("application/json"),
    );
    if let Ok(id) = http::HeaderValue::from_str(&session.connection_id()) {
        headers.insert("x-spotify-connection-id", id);
    }
    session
        .spclient()
        .request(
            &http::Method::POST,
            &format!("/connect-state/v1/connect/transfer/from/{from}/to/{to}"),
            Some(headers),
            Some(&body),
        )
        .await?;
    Ok(())
}

/// How long Spotify may take to answer.
const ANSWER: Duration = Duration::from_secs(12);
/// How long a device may take to start after Spotify said it did not answer: a speaker that was
/// asleep often starts all the same, a few seconds later.
const WAKE: Duration = Duration::from_secs(8);

async fn answered(work: impl Future<Output = anyhow::Result<()>>) -> anyhow::Result<()> {
    tokio::time::timeout(ANSWER, work)
        .await
        .map_err(|_| anyhow!("Spotify non risponde"))?
}

/// The music got to `to` (or the user has chosen another device since).
async fn arrived(to: &str) -> bool {
    let until = Instant::now() + WAKE;
    while Instant::now() < until {
        if shared().active.as_deref() == Some(to) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    false
}

/// What to do when a device did not answer a command.
#[derive(Debug, PartialEq)]
enum Again {
    /// Look whether the music got there, and if not send it again.
    IfNotArrived,
    /// Sending it twice does no harm.
    Yes,
    /// It may have been done all the same, and twice would be wrong (skipping two tracks).
    No,
}

fn again(command: &serde_json::Value) -> Again {
    match command["endpoint"].as_str() {
        Some("play") => Again::IfNotArrived,
        Some("skip_next" | "skip_prev") => Again::No,
        _ => Again::Yes,
    }
}

/// Hands the music over, or starts it, on `to`: twice if needed.
async fn deliver<F: Future<Output = anyhow::Result<()>>>(
    to: &str,
    send: impl Fn() -> F,
) -> anyhow::Result<()> {
    let Err(error) = answered(send()).await else {
        return Ok(());
    };
    log::info!("spotify connect: {to} did not answer ({error:#}), waiting for it");
    if arrived(to).await {
        return Ok(());
    }
    let Err(error) = answered(send()).await else {
        return Ok(());
    };
    if arrived(to).await {
        Ok(())
    } else {
        Err(error)
    }
}

/// Sends what LumiFi asks of the other devices, one at a time and in order. Apart from the
/// worker, which must go on answering meanwhile: to bring the music here Spotify first sends
/// LumiFi a command, and the request ends only once LumiFi has answered it.
async fn sender(session: Session, me: String, mut out: mpsc::UnboundedReceiver<Out>) {
    let mut held = None;
    loop {
        let message = match held.take() {
            Some(message) => message,
            None => match out.recv().await {
                Some(message) => message,
                None => return,
            },
        };
        match message {
            Out::Publish(_) => {}
            Out::Command { to, command } => {
                let send = || send_command(&session, &me, &to, command.clone());
                let sent = match again(&command) {
                    Again::IfNotArrived => deliver(&to, send).await,
                    Again::No => answered(send()).await,
                    Again::Yes => match answered(send()).await {
                        Ok(()) => Ok(()),
                        Err(_) => {
                            tokio::time::sleep(Duration::from_millis(400)).await;
                            answered(send()).await
                        }
                    },
                };
                if let Err(error) = sent {
                    log::warn!("spotify connect: command to {to}: {error:#}");
                    super::connect_failed(crate::tr!(
                        "Il dispositivo non ha risposto: {error}",
                        "The device did not answer: {error}",
                        "O dispositivo não respondeu: {error}",
                        "L'appareil n'a pas répondu : {error}",
                        "Das Gerät hat nicht geantwortet: {error}",
                        "El dispositivo no ha respondido: {error}"
                    ));
                }
            }
            Out::Transfer { from, to } => {
                let sent = deliver(&to, || send_transfer(&session, &from, &to)).await;
                if let Err(error) = sent {
                    log::warn!("spotify connect: transfer to {to}: {error:#}");
                    super::connect_failed(crate::tr!(
                        "Non riesco a passare la musica a quel dispositivo: {error}",
                        "Can't move the music to that device: {error}",
                        "Não foi possível passar a música para esse dispositivo: {error}",
                        "Impossible de transférer la musique vers cet appareil : {error}",
                        "Die Musik lässt sich nicht auf dieses Gerät verschieben: {error}",
                        "No se puede pasar la música a ese dispositivo: {error}"
                    ));
                }
            }
            Out::Volume { to, mut volume } => {
                // The slider moves faster than Spotify answers: only where it got to counts.
                while let Ok(next) = out.try_recv() {
                    match next {
                        Out::Volume { to: t, volume: v } if t == to => volume = v,
                        other => {
                            held = Some(other);
                            break;
                        }
                    }
                }
                if let Err(error) = answered(send_volume(&session, &me, &to, volume)).await {
                    log::warn!("spotify connect: volume: {error:#}");
                }
            }
        }
    }
}

/// For a few seconds after LumiFi took the music from a device, Spotify may still say that the
/// device is playing: old news, which must not stop LumiFi.
struct Taken {
    from: String,
    at: Instant,
}

impl Taken {
    fn is_old_news(&self, playing: Option<&str>) -> bool {
        playing == Some(self.from.as_str()) && self.at.elapsed() < Duration::from_secs(5)
    }
}

fn connection_id(message: Message) -> Result<String, librespot_core::Error> {
    message
        .headers
        .get("Spotify-Connection-Id")
        .cloned()
        .ok_or_else(|| librespot_core::Error::unavailable("connessione senza id"))
}

async fn worker(session: &Session, mut out: mpsc::UnboundedReceiver<Out>) -> anyhow::Result<()> {
    let dealer = session.dealer();
    let mut connections = dealer.listen_for("hm://pusher/v1/connections/", connection_id)?;
    let mut clusters = dealer.listen_for(
        "hm://connect-state/v1/cluster",
        Message::from_raw::<ClusterUpdate>,
    )?;
    let mut volumes = dealer.listen_for(
        "hm://connect-state/v1/connect/volume",
        Message::from_raw::<SetVolumeCommand>,
    )?;
    let mut commands = dealer.handle_for("hm://connect-state/v1/player/command")?;
    dealer.start().await?;
    log::info!("spotify connect: dealer started");
    let me = session.device_id().to_owned();
    let (to_devices, rx) = mpsc::unbounded_channel();
    tokio::spawn(sender(session.clone(), me.clone(), rx));
    // What the other devices ask, in order, apart from here for the same reason.
    let (asked, mut requests) = mpsc::unbounded_channel::<Request>();
    tokio::spawn({
        let session = session.clone();
        async move {
            while let Some(request) = requests.recv().await {
                if let Err(error) = handle(&session, request).await {
                    log::warn!("spotify connect: {error:#}");
                }
            }
        }
    });
    let mut taken: Option<Taken> = None;
    let mut state = State {
        mine: Mine {
            volume: 1.0,
            ..Default::default()
        },
        session_id: random_hex(),
        playback_id: random_hex(),
        started_at: 0,
        last_command: None,
    };
    let mut registered = false;
    loop {
        tokio::select! {
            id = connections.next() => {
                let Some(id) = id else { break };
                let Ok(id) = id else { continue };
                session.set_connection_id(&id);
                match put(session, &state, PutStateReason::NEW_DEVICE).await {
                    Ok(cluster) => {
                        registered = true;
                        shared().online = true;
                        if let Some(cluster) = cluster {
                            apply_cluster(&cluster, &me, false);
                        }
                        log::info!("spotify connect: LumiFi is a Connect device");
                    }
                    Err(error) => log::warn!("spotify connect: register: {error:#}"),
                }
            }
            update = clusters.next() => {
                let Some(update) = update else { break };
                let Ok(update) = update else { continue };
                if let Some(cluster) = update.cluster.as_ref()
                    && apply_cluster(cluster, &me, state.mine.active)
                    && !taken
                        .as_ref()
                        .is_some_and(|t| t.is_old_news(Some(&cluster.active_device_id)))
                {
                    push(Event::TookOver);
                }
            }
            volume = volumes.next() => {
                let Some(volume) = volume else { break };
                if let Ok(volume) = volume {
                    push(Event::Volume(volume.volume as f32 / 65535.));
                }
            }
            request = commands.next() => {
                let Some((request, reply)) = request else { break };
                state.last_command = Some((request.message_id, request.sent_by_device_id.clone()));
                // Answered at once: Spotify gives up after a few seconds and closes the line.
                let empty = matches!(&request.command, Command::Transfer(t) if t.data.is_none());
                let _ = reply.send(if empty { Reply::Failure } else { Reply::Success });
                let _ = asked.send(request);
            }
            message = out.recv() => {
                let Some(message) = message else { break };
                match message {
                    Out::Publish(mine) => {
                        if mine.active && (!state.mine.active || mine.track != state.mine.track) {
                            state.playback_id = random_hex();
                            if !state.mine.active {
                                state.session_id = random_hex();
                                state.started_at = now_ms() as u64;
                                taken = shared()
                                    .active
                                    .clone()
                                    .filter(|a| *a != me)
                                    .map(|from| Taken { from, at: Instant::now() });
                            }
                        }
                        let volume_only = mine.volume != state.mine.volume
                            && Mine { volume: state.mine.volume, ..mine.clone() } == state.mine;
                        state.mine = mine;
                        if registered {
                            let reason = if volume_only {
                                PutStateReason::VOLUME_CHANGED
                            } else {
                                PutStateReason::PLAYER_STATE_CHANGED
                            };
                            if let Err(error) = put(session, &state, reason).await {
                                log::warn!("spotify connect: state: {error:#}");
                            }
                        }
                    }
                    other => {
                        let _ = to_devices.send(other);
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_list_leaves_out_lumifi_and_hidden_devices() {
        let device = |name: &str, kind: DeviceType, hidden: bool| DeviceInfo {
            name: name.into(),
            device_type: EnumOrUnknown::new(kind),
            capabilities: MessageField::some(Capabilities {
                hidden,
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut cluster = Cluster {
            active_device_id: "phone".into(),
            player_state: MessageField::some(PlayerState {
                track: MessageField::some(ProvidedTrack {
                    uri: "spotify:track:abc".into(),
                    ..Default::default()
                }),
                is_playing: true,
                duration: 1000,
                ..Default::default()
            }),
            ..Default::default()
        };
        cluster
            .device
            .insert("me".into(), device("LumiFi", DeviceType::COMPUTER, false));
        cluster.device.insert(
            "phone".into(),
            device("Telefono", DeviceType::SMARTPHONE, false),
        );
        cluster.device.insert(
            "ghost".into(),
            device("Nascosto", DeviceType::SPEAKER, true),
        );
        let took_over = apply_cluster(&cluster, "me", true);
        assert!(took_over);
        let list = devices();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, Kind::Phone);
        let (device, now) = remote_now().unwrap();
        assert_eq!(device.name, "Telefono");
        assert_eq!(now.track.as_deref(), Some("abc"));
    }

    #[test]
    fn only_harmless_commands_are_sent_twice() {
        let of = |endpoint| again(&command(endpoint, serde_json::json!({})));
        assert_eq!(of("play"), Again::IfNotArrived);
        assert_eq!(of("pause"), Again::Yes);
        assert_eq!(of("skip_next"), Again::No);
        assert_eq!(of("skip_prev"), Again::No);
    }

    #[test]
    fn what_was_asked_shows_until_the_device_has_done_it() {
        let mut asked = Asked {
            paused: Some((true, Instant::now())),
            shuffle: Some((true, Instant::now())),
            volume: Some(("soloist".into(), 0.3, Instant::now())),
            seek: None,
        };
        let mut devices = vec![Remote {
            id: "soloist".into(),
            name: "LumiFi Soloist".into(),
            kind: Kind::Computer,
            volume: 0.8,
            is_spotify_app: false,
        }];
        // Spotify still says what it was before: what was asked stays.
        let mut old = RemoteNow {
            device: "soloist".into(),
            paused: false,
            position_ms: 10_000,
            at_ms: now_ms(),
            duration_ms: 200_000,
            ..Default::default()
        };
        asked.over(&mut devices, Some(&mut old));
        assert!(old.paused && old.shuffle);
        assert_eq!(devices[0].volume, 0.3);
        // Done: Spotify is believed again, and from then on.
        let mut done = RemoteNow {
            paused: true,
            shuffle: true,
            ..old.clone()
        };
        devices[0].volume = 0.3;
        asked.over(&mut devices, Some(&mut done));
        assert!(asked.paused.is_none() && asked.shuffle.is_none() && asked.volume.is_none());
        let mut later = RemoteNow {
            paused: false,
            ..done
        };
        asked.over(&mut devices, Some(&mut later));
        assert!(!later.paused);
        // Asked too long ago: Spotify wins.
        asked.paused = Some((true, Instant::now() - ASKED_FOR));
        asked.over(&mut devices, Some(&mut later));
        assert!(!later.paused);
    }

    #[test]
    fn old_news_of_the_device_left_does_not_stop_lumifi() {
        let mut taken = Taken {
            from: "alexa".into(),
            at: Instant::now(),
        };
        assert!(taken.is_old_news(Some("alexa")));
        assert!(!taken.is_old_news(Some("phone")));
        taken.at -= Duration::from_secs(6);
        assert!(!taken.is_old_news(Some("alexa")));
    }
}
