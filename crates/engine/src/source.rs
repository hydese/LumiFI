use std::fs::File;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::{MetadataOptions, StandardTag, StandardVisualKey};
use symphonia::core::units::Time;

use crate::{EngineError, Result};

/// Every decoder Symphonia ships, plus the pure-Rust Opus decoder.
static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut registry = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut registry);
    // At the fallback tier, so a first-party Symphonia Opus decoder takes over once it ships.
    registry.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
    registry
});

/// What the engine knows about the track it is about to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInfo {
    /// Short codec name, such as `flac` or `alac`.
    pub codec: String,
    /// Sample rate in hertz.
    pub sample_rate: u32,
    /// Number of channels.
    pub channels: u16,
    /// Bit depth of the source, when the container states it (lossy codecs usually don't).
    pub bits_per_sample: Option<u32>,
    /// Number of playable frames, when known.
    pub frames: Option<u64>,
}

impl TrackInfo {
    /// Length of the track, when the container states it.
    pub fn duration(&self) -> Option<Duration> {
        let frames = self.frames?;
        Some(Duration::from_secs_f64(
            frames as f64 / f64::from(self.sample_rate),
        ))
    }

    /// High resolution: above CD quality in sample rate or bit depth.
    pub fn is_hi_res(&self) -> bool {
        self.sample_rate > 48_000 || self.bits_per_sample.is_some_and(|bits| bits > 16)
    }
}

/// What the file's tags say about the track.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_number: Option<u64>,
    /// Unsynchronised lyrics stored in the file, if any.
    pub lyrics: Option<String>,
    /// ReplayGain values, when the file has them.
    pub gain: crate::dsp::GainTags,
}

/// A picture stored in the file, usually the front cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artwork {
    /// MIME type such as `image/jpeg`, when the file states it.
    pub media_type: Option<String>,
    pub data: Vec<u8>,
}

/// Music that isn't a file: a stream an app hands to the engine (Spotify, for LumiFi). Such
/// tracks travel through the engine as paths too, named like `spotify:track:…`; an app sets a
/// [`RemoteOpener`] once, and [`Source::open`] asks it for every path it recognises.
pub struct RemoteStream {
    /// The bytes of the container (Ogg Vorbis, MP3, …), readable and seekable.
    pub media: Box<dyn MediaSource>,
    /// File extension that tells the prober the format ("ogg", "mp3").
    pub extension: Option<&'static str>,
    /// What the service says about the track: these take the place of the container's tags.
    pub tags: TrackTags,
    pub artwork: Option<Artwork>,
    /// Length of the track, when the container doesn't state it (a stream usually doesn't).
    pub duration: Option<Duration>,
    /// Shown instead of the codec name ("spotify").
    pub codec: Option<String>,
}

/// Opens remote tracks for the engine. Called from the decoder thread (for the next track) and
/// from the app; it may block on the network.
pub trait RemoteOpener: Send + Sync {
    /// Whether `name` is one of this opener's tracks.
    fn handles(&self, name: &str) -> bool;
    fn open(&self, name: &str) -> std::io::Result<RemoteStream>;
}

static REMOTE: std::sync::OnceLock<Box<dyn RemoteOpener>> = std::sync::OnceLock::new();

/// Sets the opener for remote tracks (once; later calls are ignored).
pub fn set_remote_opener(opener: Box<dyn RemoteOpener>) {
    let _ = REMOTE.set(opener);
}

/// `path` names a remote track rather than a file.
pub fn is_remote(path: &Path) -> bool {
    let Some(name) = path.to_str() else {
        return false;
    };
    REMOTE.get().is_some_and(|r| r.handles(name))
}

/// A local audio file, opened and ready to decode.
pub struct Source {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    info: TrackInfo,
    tags: TrackTags,
    artwork: Option<Artwork>,
    /// Seconds per timestamp tick of the track, as (numerator, denominator).
    time_base: Option<(u32, u32)>,
    /// Frames still to drop after an accurate seek landed before the asked position.
    skip_frames: u64,
}

impl Source {
    /// Opens a file and prepares the decoder for its first audio track.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(name) = path.to_str()
            && let Some(remote) = REMOTE.get().filter(|r| r.handles(name))
        {
            let stream = remote.open(name)?;
            return Self::open_remote(stream);
        }
        let file = File::open(path)?;
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(extension);
        }
        Self::open_media(Box::new(file), hint)
    }

    fn open_remote(remote: RemoteStream) -> Result<Self> {
        let mut hint = Hint::new();
        if let Some(extension) = remote.extension {
            hint.with_extension(extension);
        }
        let mut source = Self::open_media(remote.media, hint)?;
        let gain = source.tags.gain;
        source.tags = remote.tags;
        if source.tags.gain == crate::dsp::GainTags::default() {
            source.tags.gain = gain;
        }
        source.artwork = remote.artwork.or(source.artwork);
        if source.info.frames.is_none()
            && let Some(duration) = remote.duration
        {
            source.info.frames =
                Some((duration.as_secs_f64() * f64::from(source.info.sample_rate)) as u64);
        }
        if let Some(codec) = remote.codec {
            source.info.codec = codec;
        }
        Ok(source)
    }

    fn open_media(media: Box<dyn MediaSource>, hint: Hint) -> Result<Self> {
        let stream = MediaSourceStream::new(media, MediaSourceStreamOptions::default());

        let mut reader = symphonia::default::get_probe().probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )?;

        let track = reader
            .default_track(TrackType::Audio)
            .ok_or(EngineError::NoAudioTrack)?;
        let track_id = track.id;
        let frames = track.num_frames;
        let time_base = track.time_base.map(|tb| (tb.numer.get(), tb.denom.get()));
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or(EngineError::NoAudioTrack)?
            .clone();

        let decoder = CODECS.make_audio_decoder(&params, &AudioDecoderOptions::default())?;

        let sample_rate = params
            .sample_rate
            .ok_or(EngineError::Unsupported("the sample rate is unknown"))?;
        let channels = params
            .channels
            .as_ref()
            .map(|channels| channels.count())
            .ok_or(EngineError::Unsupported("the channel layout is unknown"))?;
        let channels =
            u16::try_from(channels).map_err(|_| EngineError::Unsupported("too many channels"))?;

        let info = TrackInfo {
            codec: decoder.codec_info().short_name.to_string(),
            sample_rate,
            channels,
            bits_per_sample: params.bits_per_sample,
            frames,
        };

        let (tags, artwork) = read_tags(reader.as_mut());

        Ok(Self {
            reader,
            decoder,
            track_id,
            info,
            tags,
            artwork,
            time_base,
            skip_frames: 0,
        })
    }

    /// The track being decoded.
    pub fn info(&self) -> &TrackInfo {
        &self.info
    }

    /// The file's tags.
    pub fn tags(&self) -> &TrackTags {
        &self.tags
    }

    /// The cover stored in the file, if there is one.
    pub fn artwork(&self) -> Option<&Artwork> {
        self.artwork.as_ref()
    }

    /// Moves to `position` from the start of the track. The next block decoded starts there.
    pub fn seek(&mut self, position: Duration) -> Result<()> {
        let time = Time::try_from_secs_f64(position.as_secs_f64())
            .ok_or(EngineError::Unsupported("the position is out of range"))?;
        let seeked = self.reader.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: Some(self.track_id),
            },
        )?;
        self.decoder.reset();
        // The reader stops at the packet before the position; drop the frames in between.
        let ticks = (seeked.required_ts.get() - seeked.actual_ts.get()).max(0) as u64;
        self.skip_frames = match self.time_base {
            Some((numer, denom)) => {
                ticks * u64::from(numer) * u64::from(self.info.sample_rate) / u64::from(denom)
            }
            None => ticks,
        };
        Ok(())
    }

    /// Decodes the next block of audio into `out` as interleaved 32-bit float samples.
    ///
    /// `out` is cleared and refilled. Returns `false` once the track has ended.
    pub fn decode_next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(SymphoniaError::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => {
                    return Ok(false);
                }
                Err(error) => return Err(error.into()),
            };

            if packet.track_id != self.track_id {
                continue;
            }

            match self.decoder.decode(&packet) {
                Ok(buffer) => {
                    buffer.copy_to_vec_interleaved(out);
                    if self.skip_frames > 0 {
                        let channels = usize::from(self.info.channels.max(1));
                        let frames = (out.len() / channels) as u64;
                        let drop = self.skip_frames.min(frames);
                        out.drain(..drop as usize * channels);
                        self.skip_frames -= drop;
                    }
                    if !out.is_empty() {
                        return Ok(true);
                    }
                }
                // A damaged packet is skipped rather than ending playback.
                Err(SymphoniaError::DecodeError(reason)) => {
                    log::warn!("skipping a damaged packet: {reason}");
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

/// Reads the newest tags and the front cover (or the first picture) from the container.
fn read_tags(reader: &mut dyn FormatReader) -> (TrackTags, Option<Artwork>) {
    let mut tags = TrackTags::default();
    let mut metadata = reader.metadata();
    let Some(revision) = metadata.skip_to_latest() else {
        return (tags, None);
    };
    let containers =
        std::iter::once(&revision.media).chain(revision.per_track.iter().map(|t| &t.metadata));
    let mut artwork: Option<Artwork> = None;
    for container in containers {
        for tag in &container.tags {
            let text = |value: &std::sync::Arc<String>| Some(value.trim().to_owned());
            match &tag.std {
                Some(StandardTag::TrackTitle(v)) if tags.title.is_none() => tags.title = text(v),
                Some(StandardTag::Artist(v)) if tags.artist.is_none() => tags.artist = text(v),
                Some(StandardTag::Album(v)) if tags.album.is_none() => tags.album = text(v),
                Some(StandardTag::AlbumArtist(v)) if tags.album_artist.is_none() => {
                    tags.album_artist = text(v)
                }
                Some(StandardTag::TrackNumber(n)) if tags.track_number.is_none() => {
                    tags.track_number = Some(*n)
                }
                Some(StandardTag::Lyrics(v)) if tags.lyrics.is_none() => tags.lyrics = text(v),
                Some(StandardTag::ReplayGainTrackGain(v)) => {
                    tags.gain.track_gain = crate::dsp::parse_gain_value(v)
                }
                Some(StandardTag::ReplayGainTrackPeak(v)) => {
                    tags.gain.track_peak = crate::dsp::parse_gain_value(v)
                }
                Some(StandardTag::ReplayGainAlbumGain(v)) => {
                    tags.gain.album_gain = crate::dsp::parse_gain_value(v)
                }
                Some(StandardTag::ReplayGainAlbumPeak(v)) => {
                    tags.gain.album_peak = crate::dsp::parse_gain_value(v)
                }
                _ => {}
            }
        }
        for visual in &container.visuals {
            let is_front = matches!(visual.usage, Some(StandardVisualKey::FrontCover));
            if artwork.is_none() || is_front {
                artwork = Some(Artwork {
                    media_type: visual.media_type.clone(),
                    data: visual.data.to_vec(),
                });
            }
            if is_front {
                break;
            }
        }
    }
    (tags, artwork)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Memory;

    impl RemoteOpener for Memory {
        fn handles(&self, name: &str) -> bool {
            name.starts_with("mem:")
        }

        fn open(&self, _name: &str) -> std::io::Result<RemoteStream> {
            let mut wav = std::io::Cursor::new(Vec::new());
            {
                let spec = hound::WavSpec {
                    channels: 2,
                    sample_rate: 44_100,
                    bits_per_sample: 16,
                    sample_format: hound::SampleFormat::Int,
                };
                let mut writer = hound::WavWriter::new(&mut wav, spec).unwrap();
                for i in 0..44_100 {
                    let v = ((i as f32 * 0.05).sin() * 8000.0) as i16;
                    writer.write_sample(v).unwrap();
                    writer.write_sample(v).unwrap();
                }
                writer.finalize().unwrap();
            }
            Ok(RemoteStream {
                media: Box::new(std::io::Cursor::new(wav.into_inner())),
                extension: Some("wav"),
                tags: TrackTags {
                    title: Some("Dal servizio".into()),
                    ..TrackTags::default()
                },
                artwork: None,
                duration: Some(Duration::from_secs(1)),
                codec: Some("spotify".into()),
            })
        }
    }

    #[test]
    fn opens_remote_tracks_through_the_opener() {
        set_remote_opener(Box::new(Memory));
        let path = Path::new("mem:track:1");
        assert!(is_remote(path));
        assert!(!is_remote(Path::new("/music/a.flac")));
        let mut source = Source::open(path).unwrap();
        assert_eq!(source.tags().title.as_deref(), Some("Dal servizio"));
        assert_eq!(source.info().codec, "spotify");
        assert_eq!(source.info().duration(), Some(Duration::from_secs(1)));
        let mut out = Vec::new();
        assert!(source.decode_next(&mut out).unwrap());
        assert!(!out.is_empty());
    }
}
