//! Opens Spotify tracks for LumiFi's engine: the file is streamed by librespot (and kept in
//! the audio cache once complete), decrypted as it is read and decoded by the engine like any
//! Ogg Vorbis file. So the equalizer, the spectrum, ReplayGain (from Spotify's loudness data)
//! and gapless work on Spotify too.
//!
//! Opening needs the network, so the app first `prepare`s a track in the background and the
//! engine then takes it ready; the engine's own thread opens the next track itself when it
//! wasn't prepared in time.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail};
use librespot_audio::{AudioDecrypt, AudioFile};
use librespot_core::{SpotifyId, SpotifyUri};
use librespot_metadata::audio::{AudioFileFormat, AudioFiles, AudioItem, UniqueFields};
use lumifi_engine::dsp::GainTags;
use lumifi_engine::{Artwork, RemoteOpener, RemoteStream, TrackTags};
use symphonia::core::io::MediaSource;

use super::{TRACK_PREFIX, catalog, core, covers, soloist};

/// Spotify refuses this account the keys to play here (some accounts can't play outside
/// Spotify's own programs): the music goes to Soloist or to the Spotify app.
#[derive(Debug)]
pub struct KeyRefused;

impl std::fmt::Display for KeyRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::t(
            "Spotify non lascia suonare questo account dentro LumiFi",
        ))
    }
}

impl std::error::Error for KeyRefused {}

/// Spotify gave a key since LumiFi started: the account isn't blocked, whatever goes wrong later.
static KEY_GIVEN: AtomicBool = AtomicBool::new(false);

/// Spotify's Ogg files start with a header of its own; the Ogg stream begins here.
const OGG_START: u64 = 0xa7;
/// Where Spotify's loudness values sit in that header.
const NORMALISATION_AT: u64 = 144;

/// Formats in the order LumiFi prefers them, with their rate in kbit/s.
const FORMATS: &[(AudioFileFormat, u32)] = &[
    (AudioFileFormat::OGG_VORBIS_320, 320),
    (AudioFileFormat::MP3_320, 320),
    (AudioFileFormat::MP3_256, 256),
    (AudioFileFormat::OGG_VORBIS_160, 160),
    (AudioFileFormat::MP3_160, 160),
    (AudioFileFormat::OGG_VORBIS_96, 96),
    (AudioFileFormat::MP3_96, 96),
];

/// Tracks opened ahead of time, waiting for the engine (the newest last).
static PREPARED: LazyLock<Mutex<Vec<(String, RemoteStream)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
const KEEP_PREPARED: usize = 5;

pub struct Opener;

impl RemoteOpener for Opener {
    fn handles(&self, name: &str) -> bool {
        name.starts_with(TRACK_PREFIX)
    }

    fn open(&self, name: &str) -> std::io::Result<RemoteStream> {
        if let Some(stream) = take(name) {
            return Ok(stream);
        }
        build(name).map_err(|e| std::io::Error::other(format!("{e:#}")))
    }
}

fn take(name: &str) -> Option<RemoteStream> {
    let mut prepared = PREPARED.lock().ok()?;
    let index = prepared.iter().position(|(n, _)| n == name)?;
    Some(prepared.remove(index).1)
}

/// The track is open and waiting: the engine can start it without waiting for the network.
pub fn is_ready(path: &Path) -> bool {
    let Some(name) = path.to_str() else {
        return false;
    };
    PREPARED
        .lock()
        .is_ok_and(|p| p.iter().any(|(n, _)| n == name))
}

/// Opens the track now (blocking: call it off the main thread) so it starts at once later.
pub fn prepare(path: &Path) -> anyhow::Result<()> {
    let name = path
        .to_str()
        .ok_or_else(|| anyhow!("nome non valido"))?
        .to_owned();
    if is_ready(path) {
        return Ok(());
    }
    let stream = build(&name)?;
    if let Ok(mut prepared) = PREPARED.lock() {
        prepared.retain(|(n, _)| *n != name);
        prepared.push((name, stream));
        while prepared.len() > KEEP_PREPARED {
            prepared.remove(0);
        }
    }
    Ok(())
}

/// A stream between two offsets of another, as its own file.
struct Subfile<T> {
    inner: T,
    offset: u64,
    length: u64,
}

impl<T: Read + Seek> Read for Subfile<T> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.inner.read(buf)
    }
}

impl<T: Read + Seek> Seek for Subfile<T> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let target = match pos {
            SeekFrom::Start(at) => SeekFrom::Start(at + self.offset),
            other => other,
        };
        let at = self.inner.seek(target)?;
        Ok(at.saturating_sub(self.offset))
    }
}

impl<T: Read + Seek + Send + Sync> MediaSource for Subfile<T> {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.length.saturating_sub(self.offset))
    }
}

fn read_gain<T: Read + Seek>(file: &mut T) -> Option<GainTags> {
    file.seek(SeekFrom::Start(NORMALISATION_AT)).ok()?;
    let mut buf = [0u8; 16];
    file.read_exact(&mut buf).ok()?;
    let value = |i: usize| f32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
    let sane = |db: f32| (db.is_finite() && db.abs() < 40.0).then_some(db);
    let peak = |p: f32| (p.is_finite() && p > 0.0 && p < 4.0).then_some(p);
    Some(GainTags {
        track_gain: sane(value(0)),
        track_peak: peak(value(4)),
        album_gain: sane(value(8)),
        album_peak: peak(value(12)),
    })
}

/// Picks the item itself or, when it can't be played here, one of its alternatives (the same
/// song released again).
async fn playable(session: &librespot_core::Session, uri: SpotifyUri) -> anyhow::Result<AudioItem> {
    let item = AudioItem::get_file(session, uri).await?;
    if item.availability.is_ok() && !item.files.is_empty() {
        return Ok(item);
    }
    if let Some(alternatives) = item.alternatives.clone() {
        for alternative in alternatives.0 {
            if let Ok(alt) = AudioItem::get_file(session, alternative).await
                && alt.availability.is_ok()
                && !alt.files.is_empty()
            {
                return Ok(alt);
            }
        }
    }
    bail!("questo brano non è disponibile su Spotify nel tuo paese")
}

fn build(name: &str) -> anyhow::Result<RemoteStream> {
    // Known not to work: Soloist plays it, without asking in vain first.
    if soloist::takes_over() {
        return Err(KeyRefused.into());
    }
    let session = core::session()?;
    let uri = SpotifyUri::from_uri(name).map_err(|e| anyhow!("{e}"))?;
    let base_id = name.trim_start_matches(TRACK_PREFIX).to_owned();

    let (item, format, kbps, file, key) = core::runtime().block_on(async {
        let item = tokio::time::timeout(Duration::from_secs(20), playable(&session, uri))
            .await
            .map_err(|_| anyhow!("Spotify non risponde"))??;
        let (format, file_id, kbps) = FORMATS
            .iter()
            .find_map(|(format, kbps)| item.files.get(format).map(|id| (*format, *id, *kbps)))
            .ok_or_else(|| anyhow!("questo brano non ha un formato che LumiFi sa suonare"))?;
        let bytes_per_second = kbps as usize * 1024 / 8;
        let file = AudioFile::open(&session, file_id, bytes_per_second).await?;
        let id = SpotifyId::try_from(&item.track_id)?;
        // Without its key the file is noise: ask again a couple of times, then say so.
        let mut key = None;
        let mut refusals = 0;
        for attempt in 0..3 {
            match session.audio_key().request(id, file_id).await {
                Ok(found) => {
                    key = Some(found);
                    break;
                }
                Err(error) => {
                    log::warn!("spotify: no key for {name} (attempt {attempt}): {error}");
                    // A real "no", not a connection that dropped.
                    if error.to_string().contains("audio key error") {
                        refusals += 1;
                    }
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
            }
        }
        if key.is_some() {
            KEY_GIVEN.store(true, Ordering::Relaxed);
        } else if refusals == 3 && !KEY_GIVEN.load(Ordering::Relaxed) {
            soloist::note_refused();
            return Err(KeyRefused.into());
        } else {
            bail!("Spotify non ha dato la chiave di questo brano");
        }
        log::info!("spotify: {name} → {format:?}, {kbps} kbps");
        Ok::<_, anyhow::Error>((item, format, kbps, file, key))
    })?;

    let ogg = AudioFiles::is_ogg_vorbis(format);
    let controller = file.get_stream_loader_controller()?;
    let length = controller.len() as u64;
    let mut decrypted = AudioDecrypt::new(key, file);
    let gain = if ogg {
        read_gain(&mut decrypted).unwrap_or_default()
    } else {
        GainTags::default()
    };
    let offset = if ogg { OGG_START } else { 0 };
    decrypted.seek(SeekFrom::Start(offset))?;
    controller.set_stream_mode();
    let media = Subfile {
        inner: decrypted,
        offset,
        length,
    };

    // What the track is: from the library when it is known there (the same names everywhere),
    // otherwise from librespot.
    let known = catalog::catalog()
        .read()
        .ok()
        .and_then(|c| c.tracks.get(&base_id).cloned());
    let (artists, album, number) = match &item.unique_fields {
        UniqueFields::Track {
            artists,
            album,
            number,
            ..
        } => (
            artists.0.iter().map(|a| a.name.clone()).collect::<Vec<_>>(),
            album.clone(),
            *number,
        ),
        _ => (Vec::new(), String::new(), 0),
    };
    let track = known.unwrap_or_else(|| {
        let cover = item
            .covers
            .iter()
            .max_by_key(|c| c.width)
            .map(|c| c.url.clone());
        let track = catalog::SpTrack {
            id: base_id.clone(),
            title: item.name.clone(),
            artists: artists.clone(),
            album: album.clone(),
            duration_ms: u64::from(item.duration_ms),
            image: cover.clone(),
            image_large: cover,
            number,
            ..Default::default()
        };
        catalog::update(|c| c.add_track(track.clone()));
        track
    });
    let artwork = track
        .image_large
        .as_deref()
        .or(track.image.as_deref())
        .and_then(|url| covers::bytes_now(&covers::sized(url, true)))
        .map(|data| Artwork {
            media_type: Some("image/jpeg".into()),
            data,
        });
    Ok(RemoteStream {
        media: Box::new(media),
        extension: Some(if ogg { "ogg" } else { "mp3" }),
        tags: TrackTags {
            title: Some(track.title.clone()),
            artist: Some(track.artists.join(", ")).filter(|a| !a.is_empty()),
            album: Some(track.album.clone()).filter(|a| !a.is_empty()),
            album_artist: None,
            track_number: Some(u64::from(track.number)).filter(|n| *n > 0),
            lyrics: None,
            gain,
        },
        artwork,
        duration: Some(Duration::from_millis(u64::from(item.duration_ms))),
        codec: Some(format!("spotify-{kbps}")),
    })
}
