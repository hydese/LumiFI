//! The user's Spotify library through the same internal services the Spotify app uses
//! (librespot's session: collection, playlists, extended metadata, context-resolve), not the
//! public Web API. The Web API counts every call against the client id LumiFi signs in with,
//! which is shared by many programs and nearly always over its limit ("429"); these services
//! aren't.
//!
//! Blocking calls: run them off the main thread.

use std::collections::HashMap;
use std::future::Future;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail};
use librespot_core::{FileId, Session, SpotifyId, SpotifyUri};
use librespot_metadata::{Album, Artist, Metadata, Playlist};
use librespot_protocol::extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery};
use librespot_protocol::extension_kind::ExtensionKind;
use librespot_protocol::metadata as proto;
use librespot_protocol::playlist4_external::SelectedListContent;
use protobuf::{EnumOrUnknown, Message};

use super::catalog::{self, ArtistPage, SpAlbum, SpArtist, SpPlaylist, SpTrack, User};
use super::{Found, core};

/// Runs a request on the Spotify runtime, giving up after a while.
pub(super) fn run<T>(future: impl Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    core::runtime().block_on(async {
        tokio::time::timeout(Duration::from_secs(60), future)
            .await
            .map_err(|_| anyhow!("Spotify non risponde"))?
    })
}

pub(super) fn base62(gid: &[u8]) -> Option<String> {
    SpotifyId::from_raw(gid).ok()?.to_base62().ok()
}

fn image_url(id: &FileId) -> Option<String> {
    Some(format!("https://i.scdn.co/image/{}", id.to_base16().ok()?))
}

fn proto_image_url(file_id: &[u8]) -> Option<String> {
    image_url(&FileId::from_raw(file_id))
}

/// From a list of images: the one near 300 px and the biggest.
pub(super) fn pick(images: &[proto::Image]) -> (Option<String>, Option<String>) {
    use proto::image::Size;
    let by = |wanted: Size| {
        images
            .iter()
            .find(|i| i.size.map(|s| s.enum_value_or_default()) == Some(wanted))
            .or_else(|| images.first())
            .and_then(|i| i.file_id.as_deref())
            .and_then(proto_image_url)
    };
    let mid = by(Size::DEFAULT);
    let big = images
        .iter()
        .find(|i| i.size.map(|s| s.enum_value_or_default()) == Some(Size::LARGE))
        .and_then(|i| i.file_id.as_deref())
        .and_then(proto_image_url)
        .or_else(|| mid.clone());
    (mid, big)
}

fn track_from(id: &str, track: &proto::Track) -> SpTrack {
    let album = track.album.as_ref();
    let mut images: Vec<proto::Image> = album
        .and_then(|a| a.cover_group.as_ref())
        .map(|g| g.image.clone())
        .unwrap_or_default();
    if images.is_empty() {
        images = album.map(|a| a.cover.clone()).unwrap_or_default();
    }
    let (image, image_large) = pick(&images);
    SpTrack {
        id: id.to_owned(),
        title: track.name.clone().unwrap_or_default(),
        artists: track
            .artist
            .iter()
            .map(|a| a.name.clone().unwrap_or_default())
            .collect(),
        artist_ids: track
            .artist
            .iter()
            .filter_map(|a| a.gid.as_deref().and_then(base62))
            .collect(),
        album: album.and_then(|a| a.name.clone()).unwrap_or_default(),
        album_id: album
            .and_then(|a| a.gid.as_deref())
            .and_then(base62)
            .unwrap_or_default(),
        duration_ms: track.duration.unwrap_or(0).max(0) as u64,
        image,
        image_large,
        number: track.number.unwrap_or(0).max(0) as u32,
    }
}

/// What tracks are, many at a time (the Spotify app asks the same way).
async fn tracks(session: &Session, ids: &[String]) -> anyhow::Result<Vec<SpTrack>> {
    let mut out = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(200) {
        let request = BatchedEntityRequest {
            entity_request: chunk
                .iter()
                .map(|id| EntityRequest {
                    entity_uri: format!("spotify:track:{id}"),
                    query: vec![ExtensionQuery {
                        extension_kind: EnumOrUnknown::new(ExtensionKind::TRACK_V4),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let response = session.spclient().get_extended_metadata(request).await?;
        let mut found: HashMap<String, SpTrack> = HashMap::new();
        for array in &response.extended_metadata {
            for data in &array.extension_data {
                let Some(id) = data.entity_uri.strip_prefix("spotify:track:") else {
                    continue;
                };
                let Some(any) = data.extension_data.as_ref() else {
                    continue;
                };
                if let Ok(track) = proto::Track::parse_from_bytes(&any.value) {
                    found.insert(id.to_owned(), track_from(id, &track));
                }
            }
        }
        // In the order asked.
        out.extend(chunk.iter().filter_map(|id| found.remove(id)));
    }
    Ok(out)
}

/// Fetches the tracks not known yet and adds them to the catalog.
pub(super) async fn learn_tracks(session: &Session, ids: &[String]) -> anyhow::Result<()> {
    let missing: Vec<String> = {
        let catalog = catalog::catalog().read().map_err(|_| anyhow!("catalogo"))?;
        ids.iter()
            .filter(|id| !catalog.tracks.contains_key(*id))
            .cloned()
            .collect()
    };
    if missing.is_empty() {
        return Ok(());
    }
    let list = tracks(session, &missing).await?;
    catalog::update(|c| list.into_iter().for_each(|t| c.add_track(t)));
    Ok(())
}

// The collection (liked songs, saved albums, followed artists) ---------------------------------
//
// collection2v2 isn't among librespot's compiled protocol files: its few messages are written
// and read here by hand.

pub(super) mod wire {
    pub fn varint(out: &mut Vec<u8>, mut value: u64) {
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return;
            }
            out.push(byte | 0x80);
        }
    }

    pub fn string(out: &mut Vec<u8>, field: u32, text: &str) {
        if text.is_empty() {
            return;
        }
        bytes(out, field, text.as_bytes());
    }

    pub fn bytes(out: &mut Vec<u8>, field: u32, data: &[u8]) {
        varint(out, u64::from(field << 3 | 2));
        varint(out, data.len() as u64);
        out.extend_from_slice(data);
    }

    pub fn number(out: &mut Vec<u8>, field: u32, value: u64) {
        varint(out, u64::from(field << 3));
        varint(out, value);
    }

    /// The fields of a message: (number, value) where the value is a varint or bytes.
    pub enum Value<'a> {
        Number(u64),
        Bytes(&'a [u8]),
    }

    pub fn fields(mut data: &[u8]) -> Vec<(u32, Value<'_>)> {
        let mut out = Vec::new();
        let read_varint = |data: &mut &[u8]| -> Option<u64> {
            let mut value = 0u64;
            for shift in (0..64).step_by(7) {
                let (&byte, rest) = data.split_first()?;
                *data = rest;
                value |= u64::from(byte & 0x7f) << shift;
                if byte & 0x80 == 0 {
                    return Some(value);
                }
            }
            None
        };
        while !data.is_empty() {
            let Some(key) = read_varint(&mut data) else {
                break;
            };
            let field = (key >> 3) as u32;
            match key & 7 {
                0 => match read_varint(&mut data) {
                    Some(v) => out.push((field, Value::Number(v))),
                    None => break,
                },
                2 => {
                    let Some(len) = read_varint(&mut data) else {
                        break;
                    };
                    let len = len as usize;
                    if len > data.len() {
                        break;
                    }
                    out.push((field, Value::Bytes(&data[..len])));
                    data = &data[len..];
                }
                1 => data = data.get(8..).unwrap_or_default(),
                5 => data = data.get(4..).unwrap_or_default(),
                _ => break,
            }
        }
        out
    }
}

struct CollectionItem {
    uri: String,
    added_at: u64,
}

fn page_request(username: &str, set: &str, token: &str) -> Vec<u8> {
    let mut out = Vec::new();
    wire::string(&mut out, 1, username);
    wire::string(&mut out, 2, set);
    wire::string(&mut out, 3, token);
    wire::number(&mut out, 4, 300);
    out
}

fn read_page(data: &[u8]) -> (Vec<CollectionItem>, String) {
    let mut items = Vec::new();
    let mut next = String::new();
    for (field, value) in wire::fields(data) {
        match (field, value) {
            (1, wire::Value::Bytes(item)) => {
                let mut uri = String::new();
                let mut added_at = 0;
                let mut removed = false;
                for (f, v) in wire::fields(item) {
                    match (f, v) {
                        (1, wire::Value::Bytes(b)) => uri = String::from_utf8_lossy(b).into_owned(),
                        (2, wire::Value::Number(n)) => added_at = n,
                        (3, wire::Value::Number(n)) => removed = n != 0,
                        _ => {}
                    }
                }
                if !removed && !uri.is_empty() {
                    items.push(CollectionItem { uri, added_at });
                }
            }
            (2, wire::Value::Bytes(b)) => next = String::from_utf8_lossy(b).into_owned(),
            _ => {}
        }
    }
    (items, next)
}

fn proto_headers() -> http::HeaderMap {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "Content-Type",
        "application/vnd.collection-v2.spotify.proto"
            .parse()
            .expect("valid header"),
    );
    headers
}

async fn collection(session: &Session, set: &str) -> anyhow::Result<Vec<CollectionItem>> {
    let username = session.username();
    let mut items = Vec::new();
    let mut token = String::new();
    for _ in 0..200 {
        let body = page_request(&username, set, &token);
        let answer = session
            .spclient()
            .request(
                &http::Method::POST,
                "/collection/v2/paging",
                Some(proto_headers()),
                Some(&body),
            )
            .await?;
        let (page, next) = read_page(&answer);
        items.extend(page);
        if next.is_empty() {
            break;
        }
        token = next;
    }
    // Newest first, as Spotify shows them.
    items.sort_by_key(|i| std::cmp::Reverse(i.added_at));
    Ok(items)
}

fn ids_of(items: &[CollectionItem], kind: &str) -> Vec<String> {
    let prefix = format!("spotify:{kind}:");
    items
        .iter()
        .filter_map(|i| i.uri.strip_prefix(&prefix).map(str::to_owned))
        .collect()
}

// Calls ---------------------------------------------------------------------------------------

/// The signed-in account: name, and whether it is Premium.
pub fn account(session: &Session) -> (User, Option<String>) {
    let username = session.username();
    // The account type arrives just after connecting.
    let mut kind = None;
    for _ in 0..40 {
        kind = session.get_user_attribute("type");
        if kind.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let name = run(async {
        let answer = session
            .spclient()
            .get_user_profile(&username, Some(0), Some(0))
            .await?;
        let v: serde_json::Value = serde_json::from_slice(&answer)?;
        Ok(v["name"].as_str().map(str::to_owned))
    })
    .ok()
    .flatten()
    .filter(|n| !n.is_empty())
    .unwrap_or_else(|| username.clone());
    (User { id: username, name }, kind)
}

async fn album_full(session: &Session, id: &str) -> anyhow::Result<(SpAlbum, Vec<String>)> {
    let uri = SpotifyUri::from_uri(&format!("spotify:album:{id}")).map_err(|e| anyhow!("{e}"))?;
    let album = Album::get(session, &uri).await?;
    let covers: Vec<&librespot_metadata::image::Image> = album
        .cover_group
        .0
        .iter()
        .chain(album.covers.0.iter())
        .collect();
    let image = covers
        .iter()
        .min_by_key(|i| (i.width - 300).abs())
        .and_then(|i| image_url(&i.id));
    let tracks: Vec<String> = album
        .tracks()
        .filter_map(|t| match t {
            SpotifyUri::Track { id } => id.to_base62().ok(),
            _ => None,
        })
        .collect();
    Ok((
        SpAlbum {
            id: id.to_owned(),
            name: album.name.clone(),
            artists: album.artists.0.iter().map(|a| a.name.clone()).collect(),
            artist_ids: album
                .artists
                .0
                .iter()
                .filter_map(|a| match &a.id {
                    SpotifyUri::Artist { id } => id.to_base62().ok(),
                    _ => None,
                })
                .collect(),
            image,
            year: album.date.year().to_string(),
            tracks: tracks.clone(),
        },
        tracks,
    ))
}

async fn artist_basic(session: &Session, id: &str) -> anyhow::Result<(SpArtist, Artist)> {
    let uri = SpotifyUri::from_uri(&format!("spotify:artist:{id}")).map_err(|e| anyhow!("{e}"))?;
    let artist = Artist::get(session, &uri).await?;
    let image = artist
        .portrait_group
        .0
        .iter()
        .chain(artist.portraits.0.iter())
        .min_by_key(|i| (i.width - 300).abs())
        .and_then(|i| image_url(&i.id));
    Ok((
        SpArtist {
            id: id.to_owned(),
            name: artist.name.clone(),
            image,
        },
        artist,
    ))
}

/// Liked songs, playlists, saved albums and followed artists.
pub fn sync_library() -> anyhow::Result<()> {
    let session = core::session()?;

    // Liked songs and saved albums live together in the "collection" set.
    let saved = run(collection(&session, "collection"))?;
    let liked = ids_of(&saved, "track");
    let albums = ids_of(&saved, "album");
    log::info!(
        "spotify: {} liked songs, {} saved albums",
        liked.len(),
        albums.len()
    );
    // The first screenful at once, the rest after.
    let first: Vec<String> = liked.iter().take(60).cloned().collect();
    run(learn_tracks(&session, &first))?;
    catalog::update(|c| c.liked = liked.clone());
    run(learn_tracks(&session, &liked))?;

    // Playlists.
    let lists = run(async {
        let bytes = session.spclient().get_rootlist(0, Some(500)).await?;
        Ok(SelectedListContent::parse_from_bytes(&bytes)?)
    })?;
    let mut playlists = Vec::new();
    let me = session.username();
    // Spotify's folders come as markers around their playlists.
    let mut folders: Vec<String> = Vec::new();
    if let Some(contents) = lists.contents.as_ref() {
        for (i, item) in contents.items.iter().enumerate() {
            let uri = item.uri.as_deref().unwrap_or_default();
            if let Some(rest) = uri.strip_prefix("spotify:start-group:") {
                let name = rest.split_once(':').map(|(_, n)| n).unwrap_or(rest);
                folders.push(decode_name(name));
                continue;
            }
            if uri.starts_with("spotify:end-group:") {
                folders.pop();
                continue;
            }
            let Some(id) = uri.strip_prefix("spotify:playlist:") else {
                continue;
            };
            let meta = contents.meta_items.get(i);
            let attributes = meta.and_then(|m| m.attributes.as_ref());
            playlists.push(SpPlaylist {
                id: id.to_owned(),
                name: attributes.and_then(|a| a.name.clone()).unwrap_or_default(),
                owner: meta
                    .and_then(|m| m.owner_username.clone())
                    .unwrap_or_default(),
                image: attributes
                    .and_then(|a| a.picture.as_deref())
                    .filter(|p| !p.is_empty())
                    .and_then(proto_image_url),
                total: meta.and_then(|m| m.length).unwrap_or(0).max(0) as usize,
                snapshot: meta
                    .and_then(|m| m.revision.as_deref())
                    .map(|r| r.iter().map(|b| format!("{b:02x}")).collect())
                    .unwrap_or_default(),
                tracks: Vec::new(),
                loaded: false,
                folder: folders.join(" / "),
                editable: meta
                    .and_then(|m| m.owner_username.as_deref())
                    .is_none_or(|owner| owner == me)
                    || attributes.and_then(|a| a.collaborative) == Some(true),
                description: attributes
                    .and_then(|a| a.description.clone())
                    .unwrap_or_default(),
                public: false,
                added: item
                    .attributes
                    .as_ref()
                    .and_then(|a| a.timestamp)
                    .unwrap_or(0),
            });
        }
    }
    log::info!("spotify: {} playlists", playlists.len());
    catalog::update(|c| {
        let old = std::mem::take(&mut c.playlists);
        c.playlists = playlists
            .into_iter()
            .map(|mut p| {
                if let Some(o) = old.iter().find(|o| o.id == p.id) {
                    p.tracks = o.tracks.clone();
                    p.loaded = o.loaded && o.snapshot == p.snapshot;
                    if p.image.is_none() {
                        p.image = o.image.clone();
                    }
                }
                // Playlists without their own picture take the first track's cover.
                if p.image.is_none() {
                    p.image = p
                        .tracks
                        .first()
                        .and_then(|t| c.tracks.get(t))
                        .and_then(|t| t.image.clone());
                }
                p
            })
            .collect();
    });

    // Saved albums.
    let mut known_albums = Vec::new();
    for id in &albums {
        let known = catalog::catalog()
            .read()
            .ok()
            .and_then(|c| c.album(id).cloned())
            .filter(|a| !a.tracks.is_empty());
        match known {
            Some(album) => known_albums.push(album),
            None => match run(album_full(&session, id)) {
                Ok((album, _)) => known_albums.push(album),
                Err(error) => log::info!("spotify album {id}: {error:#}"),
            },
        }
    }
    catalog::update(|c| {
        known_albums.into_iter().for_each(|a| c.add_album(a));
        c.saved_albums = albums.clone();
    });

    // Followed artists.
    let followed = run(collection(&session, "artist"))
        .map(|items| ids_of(&items, "artist"))
        .unwrap_or_default();
    let mut artists = Vec::new();
    for id in &followed {
        let known = catalog::catalog()
            .read()
            .ok()
            .and_then(|c| c.artist(id).cloned());
        match known {
            Some(artist) => artists.push(artist),
            None => match run(artist_basic(&session, id)) {
                Ok((artist, _)) => artists.push(artist),
                Err(error) => log::info!("spotify artist {id}: {error:#}"),
            },
        }
    }
    catalog::update(|c| {
        artists.into_iter().for_each(|a| c.add_artist(a));
        c.followed = followed.clone();
    });

    // Playlists without a picture of their own show their first track's cover: that needs
    // their tracks, so they are fetched now, one after the other.
    let bare: Vec<String> = catalog::catalog()
        .read()
        .map(|c| {
            c.playlists
                .iter()
                .filter(|p| p.image.is_none() && !p.loaded)
                .map(|p| p.id.clone())
                .collect()
        })
        .unwrap_or_default();
    for id in bare {
        if let Err(error) = load_playlist(&id) {
            log::info!("spotify playlist {id}: {error:#}");
        }
    }
    Ok(())
}

pub fn load_playlist(id: &str) -> anyhow::Result<()> {
    let session = core::session()?;
    let uri =
        SpotifyUri::from_uri(&format!("spotify:playlist:{id}")).map_err(|e| anyhow!("{e}"))?;
    let playlist = run(async { Ok(Playlist::get(&session, &uri).await?) })?;
    let ids: Vec<String> = playlist
        .contents
        .items
        .0
        .iter()
        .filter_map(|item| match &item.id {
            SpotifyUri::Track { id } => id.to_base62().ok(),
            _ => None,
        })
        .collect();
    run(learn_tracks(&session, &ids))?;
    let name = playlist.attributes.name.clone();
    catalog::update(|c| {
        let cover = ids
            .first()
            .and_then(|t| c.tracks.get(t))
            .and_then(|t| t.image.clone());
        match c.playlist_mut(id) {
            Some(p) => {
                p.total = ids.len();
                p.tracks = ids.clone();
                p.loaded = true;
                if p.image.is_none() {
                    p.image = cover;
                }
            }
            None => {
                c.found_playlists.insert(
                    id.to_owned(),
                    SpPlaylist {
                        id: id.to_owned(),
                        name,
                        total: ids.len(),
                        tracks: ids.clone(),
                        loaded: true,
                        image: cover,
                        ..Default::default()
                    },
                );
            }
        }
    });
    Ok(())
}

/// Spotify's radio for a track: a playlist of songs like it, made by Spotify. Loads it and
/// gives its id.
pub fn radio(track: &str) -> anyhow::Result<String> {
    let session = core::session()?;
    let uri =
        SpotifyUri::from_uri(&format!("spotify:track:{track}")).map_err(|e| anyhow!("{e}"))?;
    let bytes = run(async { Ok(session.spclient().get_radio_for_track(&uri).await?) })?;
    let answer: serde_json::Value = serde_json::from_slice(&bytes)?;
    let id = answer["mediaItems"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["uri"].as_str())
        .find_map(|uri| uri.strip_prefix("spotify:playlist:"))
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("no radio for {track}"))?;
    load_playlist(&id)?;
    Ok(id)
}

pub fn load_album(id: &str) -> anyhow::Result<()> {
    let session = core::session()?;
    let (album, tracks) = run(album_full(&session, id))?;
    run(learn_tracks(&session, &tracks))?;
    catalog::update(|c| c.add_album(album));
    Ok(())
}

pub fn load_artist(id: &str) -> anyhow::Result<()> {
    let session = core::session()?;
    let (artist, full) = run(artist_basic(&session, id))?;
    let country = session.country();
    let top: Vec<String> = full
        .top_tracks
        .for_country(&country)
        .0
        .iter()
        .filter_map(|t| match t {
            SpotifyUri::Track { id } => id.to_base62().ok(),
            _ => None,
        })
        .collect();
    run(learn_tracks(&session, &top))?;
    let album_ids: Vec<String> = full
        .albums_current()
        .chain(full.singles_current())
        .filter_map(|a| match a {
            SpotifyUri::Album { id } => id.to_base62().ok(),
            _ => None,
        })
        .take(30)
        .collect();
    let mut albums = Vec::new();
    for album in &album_ids {
        if let Ok((a, _)) = run(album_full(&session, album)) {
            albums.push(a);
        }
    }
    catalog::update(|c| {
        c.add_artist(artist);
        albums.into_iter().for_each(|a| c.add_album(a));
        c.artist_pages.insert(
            id.to_owned(),
            ArtistPage {
                top,
                albums: album_ids,
            },
        );
    });
    Ok(())
}

/// Search through the same service the Spotify app's player uses for "spotify:search:…": it
/// finds tracks; albums and artists come from those tracks.
pub fn search(query: &str) -> anyhow::Result<Found> {
    let session = core::session()?;
    let words: Vec<String> = query.split_whitespace().map(encode).collect();
    let uri = format!("spotify:search:{}", words.join("+"));
    let context = run(async { Ok(session.spclient().get_context(&uri).await?) })?;
    let ids: Vec<String> = context
        .pages
        .iter()
        .flat_map(|p| p.tracks.iter())
        .filter_map(|t| t.uri.as_deref())
        .filter_map(|u| u.strip_prefix("spotify:track:").map(str::to_owned))
        .take(30)
        .collect();
    run(learn_tracks(&session, &ids))?;
    let (albums, artists) = {
        let catalog = catalog::catalog().read().map_err(|_| anyhow!("catalogo"))?;
        let mut albums: Vec<String> = Vec::new();
        let mut artists: Vec<(String, String)> = Vec::new();
        let mut album_rows: Vec<SpAlbum> = Vec::new();
        for id in &ids {
            if let Some(t) = catalog.tracks.get(id) {
                if !t.album_id.is_empty() && !albums.contains(&t.album_id) {
                    albums.push(t.album_id.clone());
                    album_rows.push(SpAlbum {
                        id: t.album_id.clone(),
                        name: t.album.clone(),
                        artists: t.artists.iter().take(1).cloned().collect(),
                        artist_ids: t.artist_ids.iter().take(1).cloned().collect(),
                        image: t.image.clone(),
                        ..Default::default()
                    });
                }
                for (name, artist_id) in t.artists.iter().zip(&t.artist_ids) {
                    if !artists.iter().any(|(id, _)| id == artist_id) {
                        artists.push((artist_id.clone(), name.clone()));
                    }
                }
            }
        }
        drop(catalog);
        catalog::update(|c| {
            for album in album_rows {
                if c.album(&album.id).is_none() {
                    c.add_album(album);
                }
            }
            for (id, name) in &artists {
                if c.artist(id).is_none() {
                    c.add_artist(SpArtist {
                        id: id.clone(),
                        name: name.clone(),
                        image: None,
                    });
                }
            }
        });
        (
            albums,
            artists
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<String>>(),
        )
    };
    Ok(Found {
        query: query.to_owned(),
        tracks: ids,
        albums: albums.into_iter().take(10).collect(),
        artists: artists.into_iter().take(10).collect(),
        playlists: Vec::new(),
        people: Vec::new(),
    })
}

/// The heart: adds to or removes from the collection, as the Spotify app does.
pub fn set_liked(id: &str, liked: bool) -> anyhow::Result<()> {
    let session = core::session()?;
    let username = session.username();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut item = Vec::new();
    wire::string(&mut item, 1, &format!("spotify:track:{id}"));
    wire::number(&mut item, 2, now);
    if !liked {
        wire::number(&mut item, 3, 1);
    }
    let mut body = Vec::new();
    wire::string(&mut body, 1, &username);
    wire::string(&mut body, 2, "collection");
    wire::bytes(&mut body, 3, &item);
    run(async {
        session
            .spclient()
            .request(
                &http::Method::POST,
                "/collection/v2/write",
                Some(proto_headers()),
                Some(&body),
            )
            .await?;
        Ok(())
    })?;
    if liked {
        run(learn_tracks(&session, &[id.to_owned()]))?;
    }
    Ok(())
}

/// A folder name as the rootlist writes it ("Studio+e+lavoro", "%C3%A8").
fn decode_name(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                match u8::from_str_radix(
                    std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""),
                    16,
                ) {
                    Ok(b) => {
                        out.push(b);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encoding for addresses and forms.
pub(super) fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Fails unless the account is Premium (the only accounts Spotify lets other programs play).
pub fn require_premium(kind: Option<&str>) -> anyhow::Result<()> {
    match kind {
        Some("premium") | None => Ok(()),
        Some(other) => bail!(
            "Serve Spotify Premium (questo account è «{other}»): con un account gratuito Spotify non lascia suonare i brani in altri programmi"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_pages_round_trip() {
        // A response as the service writes it: two items (one removed) and a next token.
        let item = |uri: &str, at: u64, removed: bool| {
            let mut out = Vec::new();
            wire::string(&mut out, 1, uri);
            wire::number(&mut out, 2, at);
            if removed {
                wire::number(&mut out, 3, 1);
            }
            out
        };
        let mut page = Vec::new();
        wire::bytes(&mut page, 1, &item("spotify:track:a", 5, false));
        wire::bytes(&mut page, 1, &item("spotify:track:b", 6, true));
        wire::bytes(&mut page, 1, &item("spotify:album:c", 7, false));
        wire::string(&mut page, 2, "next");
        let (items, next) = read_page(&page);
        assert_eq!(next, "next");
        assert_eq!(items.len(), 2);
        assert_eq!(ids_of(&items, "track"), vec!["a"]);
        assert_eq!(ids_of(&items, "album"), vec!["c"]);
        // And a request reads back as written.
        let request = page_request("leo", "collection", "");
        let fields = wire::fields(&request);
        assert!(matches!(fields[0], (1, wire::Value::Bytes(b"leo"))));
        assert!(matches!(fields[2], (4, wire::Value::Number(300))));
    }

    #[test]
    fn premium_only() {
        assert!(require_premium(Some("premium")).is_ok());
        assert!(require_premium(Some("free")).is_err());
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(encode("città d'oro"), "citt%C3%A0%20d%27oro");
    }
}
