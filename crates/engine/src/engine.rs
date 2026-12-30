//! The playback engine LumiFi uses: one output stream that stays open across tracks.
//!
//! A decoder thread reads the current track and, when it ends, goes straight on with the next
//! one (gapless), writing into a lock-free ring buffer. The audio callback only copies from the
//! ring, applies the equalizer and the volume, and counts frames. The stream runs at the track's
//! own sample rate whenever the device allows it; a track at another rate that follows without a
//! pause is resampled so the music does not stop.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::dsp::{EqSettings, Equalizer, ReplayGain, Resampler, Varispeed};
use crate::output::{self, MAX_CHANNELS};
use crate::{Artwork, EngineError, Result, Source, TrackInfo, TrackTags};

/// Decoded audio kept ready ahead of the device, in seconds.
const BUFFER_SECONDS: usize = 2;
/// How long the decoder waits when the ring is full.
const DECODER_IDLE: Duration = Duration::from_millis(5);

/// What `load` found in the file.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub path: PathBuf,
    pub info: TrackInfo,
    pub tags: TrackTags,
    pub artwork: Option<Artwork>,
}

/// A track opened and already at its place, ready for [`Engine::load_opened`].
pub struct Opened {
    path: PathBuf,
    start: Duration,
    source: Source,
    /// The output already looked after for it, if any: how things stood, and the new stream
    /// (`None`: the one there will do).
    output: Option<(Option<Running>, Option<Output>)>,
}

/// The stream there is, as far as choosing another goes.
#[derive(Debug, Clone, PartialEq)]
struct Running {
    rate: u32,
    channels: u16,
    requested: Option<String>,
    matched: bool,
}

/// All it takes to open the output for a track, away from the engine: opening a device takes
/// time, and on Windows it makes the thread's windows answer in the middle of it, so it never
/// happens on the app's own thread.
#[derive(Clone)]
pub struct OutputPlan {
    device: Option<String>,
    match_rate: bool,
    running: Option<Running>,
    shared: Arc<Shared>,
}

/// State shared with the audio callback and the decoder.
struct Shared {
    paused: AtomicBool,
    volume: AtomicU32,
    /// Stream frames sent to the device since the last flush.
    played: AtomicU64,
    /// Where the callback reads from; swapped on every flush.
    consumer: Mutex<Option<Consumer<f32>>>,
    eq: Mutex<EqSettings>,
    eq_version: AtomicU64,
    /// What is playing, for the equalizer's live spectrum.
    scope: crate::spectrum::Scope,
    /// How long one track fades into the next, in milliseconds (0: straight on, gapless).
    crossfade_ms: AtomicU32,
    /// How much faster (or slower) than normal it plays, in millionths.
    nudge: AtomicI32,
}

/// One track in the stream, from the frame it starts at.
#[derive(Debug, Clone)]
struct Entry {
    path: PathBuf,
    start_frame: u64,
    start_pos: Duration,
}

#[derive(Default)]
struct Timeline {
    entries: Vec<Entry>,
    /// The track to go on with when the current one ends.
    next: Option<PathBuf>,
    /// Stream frames queued in all, once `done`.
    written: u64,
    /// The decoder has nothing more to write.
    done: bool,
}

struct Output {
    stream: cpal::Stream,
    rate: u32,
    channels: u16,
    device_name: String,
    /// The device asked for (`None`: the system default) when this stream was built.
    requested: Option<String>,
    /// It was opened to follow the tracks' own rates.
    matched: bool,
}

struct Decoder {
    stop: Arc<AtomicBool>,
}

pub struct Engine {
    device: Option<String>,
    output: Option<Output>,
    shared: Arc<Shared>,
    /// Each decoder has its own: one told to stop may still be waiting for the network, and
    /// must not touch what plays after it.
    timeline: Arc<Mutex<Timeline>>,
    decoder: Option<Decoder>,
    replaygain: ReplayGain,
    gapless: bool,
    match_rate: bool,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        Self {
            device: None,
            output: None,
            shared: Arc::new(Shared {
                paused: AtomicBool::new(true),
                volume: AtomicU32::new(1.0f32.to_bits()),
                played: AtomicU64::new(0),
                consumer: Mutex::new(None),
                eq: Mutex::new(EqSettings::default()),
                eq_version: AtomicU64::new(0),
                scope: crate::spectrum::Scope::default(),
                crossfade_ms: AtomicU32::new(0),
                nudge: AtomicI32::new(0),
            }),
            timeline: Arc::new(Mutex::new(Timeline::default())),
            decoder: None,
            replaygain: ReplayGain::Off,
            gapless: true,
            match_rate: true,
        }
    }

    // Settings --------------------------------------------------------------------------------

    /// Chooses the output device by name (`None`: follow the system). Takes effect at the next
    /// `load` or `seek`.
    pub fn set_device(&mut self, device: Option<String>) {
        if self.device != device {
            self.device = device;
        }
    }

    pub fn set_volume(&self, volume: f32) {
        self.shared
            .volume
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_eq(&self, settings: EqSettings) {
        if let Ok(mut eq) = self.shared.eq.lock() {
            *eq = settings;
        }
        self.shared.eq_version.fetch_add(1, Ordering::Release);
    }

    /// Takes effect from the next track that starts.
    /// Starts or stops copying what plays for [`Engine::spectrum`] (costs a little on the
    /// audio thread, so only while the spectrum is on screen).
    pub fn set_spectrum(&self, on: bool) {
        self.shared.scope.set_on(on);
    }

    /// The live spectrum: `bands` levels in dB from 20 Hz to 20 kHz. Silence when paused.
    pub fn spectrum(&self, bands: usize) -> Vec<f32> {
        if self.is_paused() {
            return vec![-120.0; bands];
        }
        let (samples, rate) = self.shared.scope.snapshot();
        crate::spectrum::bands(&samples, rate, bands)
    }

    pub fn set_replaygain(&mut self, mode: ReplayGain) {
        self.replaygain = mode;
    }

    pub fn set_gapless(&mut self, on: bool) {
        self.gapless = on;
    }

    /// Whether the device runs at each track's own sample rate (the default) or always at the
    /// system's. Takes effect at the next `load`.
    pub fn set_match_rate(&mut self, on: bool) {
        self.match_rate = on;
    }

    /// How long the end of a track fades into the start of the next (zero: none). Applies
    /// from the next change of track; needs gapless on and the track's length known.
    pub fn set_crossfade(&self, length: Duration) {
        let ms = length.as_millis().min(12_000) as u32;
        self.shared.crossfade_ms.store(ms, Ordering::Relaxed);
    }

    // Playing ---------------------------------------------------------------------------------

    /// Opens `path` at `start`: the music already queued is dropped and this track begins
    /// (paused unless `play`).
    pub fn load(&mut self, path: &Path, start: Duration, play: bool) -> Result<Loaded> {
        self.stop_decoder();
        self.load_opened(Self::open(path, start)?, play)
    }

    /// Opens `path` at `start` without playing it. For a remote track this waits for the
    /// network: call it off the main thread, then hand the result to [`Engine::load_opened`].
    pub fn open(path: &Path, start: Duration) -> Result<Opened> {
        let mut source = Source::open(path)?;
        if !start.is_zero() {
            source.seek(start)?;
        }
        Ok(Opened {
            path: path.to_path_buf(),
            start,
            source,
            output: None,
        })
    }

    /// Like `open`, with the output made ready too. Off the main thread as well.
    pub fn open_with(path: &Path, start: Duration, plan: &OutputPlan) -> Result<Opened> {
        let mut opened = Self::open(path, start)?;
        let info = opened.source.info();
        let output = open_output(plan, info.sample_rate, info.channels)?;
        opened.output = Some((plan.running.clone(), output));
        Ok(opened)
    }

    /// What [`Engine::open_with`] needs to know.
    pub fn output_plan(&self) -> OutputPlan {
        OutputPlan {
            device: self.device.clone(),
            match_rate: self.match_rate,
            running: self.output.as_ref().map(|o| Running {
                rate: o.rate,
                channels: o.channels,
                requested: o.requested.clone(),
                matched: o.matched,
            }),
            shared: Arc::clone(&self.shared),
        }
    }

    /// Like `load`, with a track already opened.
    pub fn load_opened(&mut self, opened: Opened, play: bool) -> Result<Loaded> {
        self.stop_decoder();
        let Opened {
            path,
            start,
            source,
            output,
        } = opened;
        let info = source.info().clone();
        let tags = source.tags().clone();
        let artwork = source.artwork().cloned();
        let channels = usize::from(info.channels);
        if channels == 0 || channels > MAX_CHANNELS {
            return Err(EngineError::Unsupported("more than 8 channels"));
        }
        let plan = self.output_plan();
        match output {
            Some((before, fresh))
                if fresh
                    .as_ref()
                    .map_or(before == plan.running, |o| o.requested == plan.device) =>
            {
                self.take_output(fresh)
            }
            _ => {
                let (rate, channels) = (info.sample_rate, info.channels);
                let fresh = thread::scope(|scope| {
                    scope
                        .spawn(|| open_output(&plan, rate, channels))
                        .join()
                        .unwrap_or(Err(EngineError::NoOutputDevice))
                })?;
                self.take_output(fresh);
            }
        }
        let (rate, out_channels) = {
            let output = self.output.as_ref().expect("ensured above");
            (output.rate, usize::from(output.channels))
        };

        // Flush: the callback stops reading the old ring before the new one goes in.
        let capacity = rate as usize * out_channels * BUFFER_SECONDS;
        let (producer, consumer) = RingBuffer::<f32>::new(capacity);
        self.shared.paused.store(!play, Ordering::Relaxed);
        self.set_nudge(0);
        if let Ok(mut slot) = self.shared.consumer.lock() {
            *slot = None;
            self.shared.played.store(0, Ordering::Relaxed);
            *slot = Some(consumer);
        }
        // What comes next is decided again by the caller after a load.
        self.timeline = Arc::new(Mutex::new(Timeline {
            entries: vec![Entry {
                path: path.clone(),
                start_frame: 0,
                start_pos: start,
            }],
            ..Timeline::default()
        }));

        let stop = Arc::new(AtomicBool::new(false));
        let job = DecodeJob {
            source: Some(source),
            rate,
            channels: out_channels,
            producer,
            shared: Arc::clone(&self.shared),
            timeline: Arc::clone(&self.timeline),
            stop: Arc::clone(&stop),
            replaygain: self.replaygain,
            gapless: self.gapless,
            start,
        };
        thread::Builder::new()
            .name("lumifi-decoder".into())
            .spawn(move || job.run())?;
        self.decoder = Some(Decoder { stop });
        Ok(Loaded {
            path,
            info,
            tags,
            artwork,
        })
    }

    /// The track to continue with, without a pause, when the current one ends.
    pub fn set_next(&self, next: Option<PathBuf>) {
        if let Ok(mut timeline) = self.timeline.lock() {
            timeline.next = next;
        }
    }

    /// Jumps within the current track, keeping what comes next.
    pub fn seek(&mut self, position: Duration) -> Result<Loaded> {
        let Some(path) = self.current_path() else {
            return Err(EngineError::Unsupported("nothing is loaded"));
        };
        let next = self.timeline.lock().ok().and_then(|t| t.next.clone());
        let play = !self.is_paused();
        let loaded = self.load(&path, position, play)?;
        self.set_next(next);
        Ok(loaded)
    }

    pub fn pause(&self) {
        self.shared.paused.store(true, Ordering::Relaxed);
    }

    pub fn resume(&self) {
        self.shared.paused.store(false, Ordering::Relaxed);
    }

    /// Plays faster (or slower) than normal by this many millionths: up to 1%, too little to
    /// hear. Zero, and every `load`, goes back to normal. The position stays right.
    pub fn set_nudge(&self, millionths: i32) {
        self.shared
            .nudge
            .store(millionths.clamp(-10_000, 10_000), Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    /// Stops and forgets the current track.
    pub fn clear(&mut self) {
        self.stop_decoder();
        if let Ok(mut slot) = self.shared.consumer.lock() {
            *slot = None;
        }
        self.timeline = Arc::new(Mutex::new(Timeline::default()));
        self.shared.paused.store(true, Ordering::Relaxed);
    }

    // Reading ---------------------------------------------------------------------------------

    /// How many tracks the engine has gone on to by itself since the last `load`.
    pub fn track_index(&self) -> usize {
        let played = self.shared.played.load(Ordering::Relaxed);
        self.timeline
            .lock()
            .map(|t| {
                t.entries
                    .iter()
                    .rposition(|e| e.start_frame <= played)
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    }

    /// The track the listener hears now (after a gapless change, the new one).
    pub fn current_path(&self) -> Option<PathBuf> {
        let played = self.shared.played.load(Ordering::Relaxed);
        let timeline = self.timeline.lock().ok()?;
        current_entry(&timeline.entries, played).map(|e| e.path.clone())
    }

    /// How far into the current track the listener is.
    pub fn position(&self) -> Duration {
        let Some(rate) = self.output.as_ref().map(|o| o.rate) else {
            return Duration::ZERO;
        };
        let played = self.shared.played.load(Ordering::Relaxed);
        let Ok(timeline) = self.timeline.lock() else {
            return Duration::ZERO;
        };
        match current_entry(&timeline.entries, played) {
            Some(entry) => {
                entry.start_pos
                    + Duration::from_secs_f64((played - entry.start_frame) as f64 / f64::from(rate))
            }
            None => Duration::ZERO,
        }
    }

    /// True once everything decoded has been heard and nothing comes next.
    pub fn is_finished(&self) -> bool {
        let played = self.shared.played.load(Ordering::Relaxed);
        self.timeline
            .lock()
            .is_ok_and(|t| t.done && played >= t.written)
    }

    /// The device the sound goes to, and the rate the stream runs at.
    pub fn output_description(&self) -> Option<(String, u32)> {
        self.output
            .as_ref()
            .map(|o| (o.device_name.clone(), o.rate))
    }

    // Inside ----------------------------------------------------------------------------------

    /// Tells the decoder to stop, without waiting: it may be reading from the network.
    fn stop_decoder(&mut self) {
        if let Some(decoder) = self.decoder.take() {
            decoder.stop.store(true, Ordering::Relaxed);
        }
    }

    fn take_output(&mut self, fresh: Option<Output>) {
        if let Some(fresh) = fresh
            && let Some(old) = self.output.replace(fresh)
        {
            let _ = old.stream.pause();
        }
    }
}

/// Opens the stream when there is none, the device or the way of choosing the rate changed, or
/// the track's own rate is possible and the stream runs at another one. `None`: the stream there
/// is will do.
fn open_output(plan: &OutputPlan, rate: u32, channels: u16) -> Result<Option<Output>> {
    let must = match &plan.running {
        None => true,
        Some(o) => {
            o.requested != plan.device
                || o.matched != plan.match_rate
                || o.channels < channels.max(2)
        }
    };
    let rate_differs = plan.match_rate && plan.running.as_ref().is_some_and(|o| o.rate != rate);
    if !must && !rate_differs {
        return Ok(None);
    }
    let device = output::device_named(plan.device.as_deref())?;
    let config = output::pick_lasting_config(&device, rate, channels, plan.match_rate)?;
    if !must
        && plan
            .running
            .as_ref()
            .is_some_and(|o| o.rate == config.stream.sample_rate)
    {
        // The device cannot run at the track's rate either way: keep the stream.
        return Ok(None);
    }
    let device_name = device
        .description()
        .map(|d| d.to_string())
        .unwrap_or_else(|_| "default device".to_owned());
    let stream_rate = config.stream.sample_rate;
    let stream_channels = config.device_channels;
    let stream = build_stream(&device, &config, Arc::clone(&plan.shared))?;
    stream.play()?;
    log::info!("output: {device_name} at {stream_rate} Hz, {stream_channels} channels");
    Ok(Some(Output {
        stream,
        rate: stream_rate,
        channels: stream_channels,
        device_name,
        requested: plan.device.clone(),
        matched: plan.match_rate,
    }))
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop_decoder();
        if let Some(output) = self.output.take() {
            let _ = output.stream.pause();
        }
    }
}

fn current_entry(entries: &[Entry], played: u64) -> Option<&Entry> {
    entries.iter().rev().find(|e| e.start_frame <= played)
}

fn build_stream(
    device: &cpal::Device,
    config: &output::OutputConfig,
    shared: Arc<Shared>,
) -> Result<cpal::Stream> {
    let channels = usize::from(config.device_channels);
    let rate = config.stream.sample_rate;
    let mut eq_version = u64::MAX;
    let mut equalizer = Equalizer::new(&EqSettings::default(), channels, rate);
    let mut varispeed = Varispeed::default();
    shared.scope.set_rate(rate);
    let stream = device.build_output_stream(
        config.stream,
        move |data: &mut [f32], _| {
            let state = &shared;
            if state.paused.load(Ordering::Relaxed) {
                data.fill(0.0);
                return;
            }
            // A new equalizer setting: glide to it (without ever waiting on a lock).
            let version = state.eq_version.load(Ordering::Acquire);
            if version != eq_version
                && let Ok(settings) = state.eq.try_lock()
            {
                equalizer.retarget(&settings);
                eq_version = version;
            }
            let Ok(mut slot) = state.consumer.try_lock() else {
                data.fill(0.0);
                return;
            };
            let Some(consumer) = slot.as_mut() else {
                data.fill(0.0);
                return;
            };
            let volume = f32::from_bits(state.volume.load(Ordering::Relaxed));
            let scope = state.scope.is_on();
            let speed = 1.0 + f64::from(state.nudge.load(Ordering::Relaxed)) / 1e6;
            let mut played = 0_u64;
            if state.played.load(Ordering::Relaxed) == 0 {
                // Another track: nothing left of the one before.
                varispeed = Varispeed::default();
            }
            for frame in data.chunks_mut(channels) {
                let taken = varispeed.frame(speed, frame, |f| {
                    if consumer.slots() < f.len() {
                        return false;
                    }
                    for sample in f.iter_mut() {
                        *sample = consumer.pop().unwrap_or(0.0);
                    }
                    true
                });
                let Some(taken) = taken else {
                    frame.fill(0.0);
                    continue;
                };
                equalizer.process_frame(frame);
                if scope {
                    state.scope.push(frame);
                }
                // At full volume the samples are left exactly as decoded.
                if volume != 1.0 {
                    frame.iter_mut().for_each(|sample| *sample *= volume);
                }
                played += taken;
            }
            state.played.fetch_add(played, Ordering::Relaxed);
        },
        |error| log::error!("audio output error: {error}"),
        None,
    )?;
    Ok(stream)
}

/// Everything the decoder thread needs.
struct DecodeJob {
    /// The first track (taken when decoding starts).
    source: Option<Source>,
    rate: u32,
    channels: usize,
    producer: Producer<f32>,
    shared: Arc<Shared>,
    timeline: Arc<Mutex<Timeline>>,
    stop: Arc<AtomicBool>,
    replaygain: ReplayGain,
    gapless: bool,
    /// Where in the first track decoding began.
    start: Duration,
}

/// One track being decoded into the stream's rate and channel layout.
struct Track {
    source: Source,
    resampler: Option<Resampler>,
    gain: f32,
    in_channels: usize,
    /// The source's frames read so far, counting from the start of the track.
    read: u64,
}

impl Track {
    fn new(
        source: Source,
        rate: u32,
        channels: usize,
        replaygain: ReplayGain,
        at: Duration,
    ) -> Self {
        let info = source.info().clone();
        let gain = source.tags().gain.factor(replaygain);
        Self {
            resampler: (info.sample_rate != rate)
                .then(|| Resampler::new(info.sample_rate, rate, channels)),
            gain,
            in_channels: usize::from(info.channels).max(1),
            read: (at.as_secs_f64() * f64::from(info.sample_rate)) as u64,
            source,
        }
    }

    /// Stream frames left until the end, when the track's length is known.
    fn left(&self, rate: u32) -> Option<u64> {
        let info = self.source.info();
        let left = info.frames?.saturating_sub(self.read);
        Some(left * u64::from(rate) / u64::from(info.sample_rate.max(1)))
    }

    /// Decodes the next block and appends it to `out`, ready for the stream. False at the end.
    fn decode(
        &mut self,
        channels: usize,
        block: &mut Vec<f32>,
        mapped: &mut Vec<f32>,
        out: &mut Vec<f32>,
    ) -> bool {
        match self.source.decode_next(block) {
            Ok(true) => {}
            Ok(false) => return false,
            Err(error) => {
                log::warn!("decoding stopped: {error}");
                return false;
            }
        }
        self.read += (block.len() / self.in_channels) as u64;
        // To the stream's channel layout.
        mapped.clear();
        let mut out_frame = [0.0f32; MAX_CHANNELS];
        for frame in block.chunks(self.in_channels) {
            output::map_frame(frame, &mut out_frame[..channels]);
            mapped.extend_from_slice(&out_frame[..channels]);
        }
        if self.gain != 1.0 {
            mapped.iter_mut().for_each(|s| *s *= self.gain);
        }
        match &mut self.resampler {
            Some(r) => r.process(mapped, out),
            None => out.extend_from_slice(mapped),
        }
        true
    }
}

/// The next track while it fades in over the end of the current one.
struct Incoming {
    track: Track,
    /// Its decoded samples not yet mixed in.
    ahead: Vec<f32>,
    /// Stream frames of the fade done so far, and in all.
    done: u64,
    length: u64,
    ended: bool,
}

/// Equal-power fade: how loud the old and the new track are at `t` (0 to 1) of the fade.
fn crossfade_gains(t: f32) -> (f32, f32) {
    let angle = t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (angle.cos(), angle.sin())
}

impl DecodeJob {
    fn run(mut self) {
        let mut block = Vec::new();
        let mut mapped = Vec::new();
        let mut out = Vec::new();
        let mut written: u64 = 0;
        let channels = self.channels;
        let Some(first) = self.source.take() else {
            return;
        };
        let mut current = Track::new(first, self.rate, channels, self.replaygain, self.start);
        let mut incoming: Option<Incoming> = None;
        'tracks: loop {
            loop {
                if self.stop.load(Ordering::Relaxed) {
                    return;
                }
                out.clear();
                if !current.decode(channels, &mut block, &mut mapped, &mut out) {
                    break;
                }
                // Near the end: the next track starts fading in.
                let fade = u64::from(self.shared.crossfade_ms.load(Ordering::Relaxed))
                    * u64::from(self.rate)
                    / 1000;
                if incoming.is_none()
                    && self.gapless
                    && fade > 0
                    && let Some(left) = current.left(self.rate)
                    && left <= fade
                    && left > 0
                    && let Some(next) = self.timeline.lock().ok().and_then(|mut t| t.next.take())
                {
                    match Source::open(&next) {
                        Ok(source) => {
                            if let Ok(mut timeline) = self.timeline.lock() {
                                timeline.entries.push(Entry {
                                    path: next,
                                    start_frame: written,
                                    start_pos: Duration::ZERO,
                                });
                            }
                            incoming = Some(Incoming {
                                track: Track::new(
                                    source,
                                    self.rate,
                                    channels,
                                    self.replaygain,
                                    Duration::ZERO,
                                ),
                                ahead: Vec::new(),
                                done: 0,
                                length: left + (out.len() / channels) as u64,
                                ended: false,
                            });
                        }
                        Err(error) => log::warn!("cannot fade into {}: {error}", next.display()),
                    }
                }
                if let Some(inc) = incoming.as_mut() {
                    while !inc.ended && inc.ahead.len() < out.len() {
                        if !inc
                            .track
                            .decode(channels, &mut block, &mut mapped, &mut inc.ahead)
                        {
                            inc.ended = true;
                        }
                    }
                    let take = inc.ahead.len().min(out.len());
                    for (i, frame) in out.chunks_mut(channels).enumerate() {
                        let t = (inc.done + i as u64) as f32 / inc.length.max(1) as f32;
                        let (old, new) = crossfade_gains(t);
                        for (c, sample) in frame.iter_mut().enumerate() {
                            let j = i * channels + c;
                            let added = if j < take { inc.ahead[j] } else { 0.0 };
                            *sample = *sample * old + added * new;
                        }
                    }
                    inc.ahead.drain(..take);
                    inc.done += (out.len() / channels) as u64;
                }
                if !self.push(&out) {
                    return;
                }
                written += (out.len() / channels) as u64;
            }
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            // The track ended. If the next one was fading in, it simply goes on.
            if let Some(inc) = incoming.take() {
                if !self.push(&inc.ahead) {
                    return;
                }
                written += (inc.ahead.len() / channels) as u64;
                current = inc.track;
                continue 'tracks;
            }
            if !self.gapless {
                break 'tracks;
            }
            let next = self.timeline.lock().ok().and_then(|mut t| t.next.take());
            let Some(path) = next else {
                break 'tracks;
            };
            match Source::open(&path) {
                Ok(source) => {
                    current =
                        Track::new(source, self.rate, channels, self.replaygain, Duration::ZERO);
                    if let Ok(mut timeline) = self.timeline.lock() {
                        timeline.entries.push(Entry {
                            path,
                            start_frame: written,
                            start_pos: Duration::ZERO,
                        });
                    }
                }
                Err(error) => {
                    log::warn!("cannot continue with {}: {error}", path.display());
                    break 'tracks;
                }
            }
        }
        if let Ok(mut timeline) = self.timeline.lock() {
            timeline.written = written;
            timeline.done = true;
        }
    }

    /// Writes all of `samples`, waiting while the ring is full. False if told to stop.
    fn push(&mut self, samples: &[f32]) -> bool {
        let mut done = 0;
        while done < samples.len() {
            if self.stop.load(Ordering::Relaxed) {
                return false;
            }
            let free = self.producer.slots().min(samples.len() - done);
            if free == 0 {
                thread::sleep(DECODER_IDLE);
                continue;
            }
            if let Ok(chunk) = self.producer.write_chunk_uninit(free) {
                chunk.fill_from_iter(samples[done..done + free].iter().copied());
                done += free;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_current_track_follows_the_frames_played() {
        let entries = vec![
            Entry {
                path: "a".into(),
                start_frame: 0,
                start_pos: Duration::from_secs(10),
            },
            Entry {
                path: "b".into(),
                start_frame: 1_000,
                start_pos: Duration::ZERO,
            },
        ];
        assert_eq!(
            current_entry(&entries, 999).unwrap().path,
            PathBuf::from("a")
        );
        assert_eq!(
            current_entry(&entries, 1_000).unwrap().path,
            PathBuf::from("b")
        );
        assert!(current_entry(&[], 5).is_none());
    }

    #[test]
    fn the_crossfade_keeps_the_loudness() {
        let (old, new) = crossfade_gains(0.0);
        assert_eq!((old, new), (1.0, 0.0));
        let (old, new) = crossfade_gains(0.5);
        assert!((old * old + new * new - 1.0).abs() < 1e-5);
        let (old, new) = crossfade_gains(1.0);
        assert!(old.abs() < 1e-6 && (new - 1.0).abs() < 1e-6);
    }
}
