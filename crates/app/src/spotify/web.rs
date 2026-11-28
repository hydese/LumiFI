//! Spotify's Web API: the user's library, playlists, albums, artists, search and the heart.
//! Blocking calls (run them off the main thread), with the token refreshed on 401 and a wait
//! when Spotify asks to slow down (429).

use std::time::Duration;

use anyhow::{anyhow, bail};
use serde_json::Value;

use super::catalog::{self, ArtistPage, SpAlbum, SpArtist, SpPlaylist, SpTrack, User};
use super::{Found, core};

const API: &str = "https://api.spotify.com/v1";

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

enum Method {
    Get,
    Put,
    Delete,
}

fn call(method: Method, url: &str) -> anyhow::Result<Value> {
    let url = if url.starts_with("https://") {
        url.to_owned()
    } else {
        format!("{API}{url}")
    };
    let agent = agent();
    let mut token = core::access_token()?;
    // However Spotify answers, a call gives up within this time.
    let deadline = std::time::Instant::now() + Duration::from_secs(45);
    for attempt in 0..5 {
        if std::time::Instant::now() > deadline {
            break;
        }
        let bearer = format!("Bearer {token}");
        let result = match method {
            Method::Get => agent.get(&url).header("Authorization", &bearer).call(),
            Method::Delete => agent.delete(&url).header("Authorization", &bearer).call(),
            Method::Put => agent
                .put(&url)
                .header("Authorization", &bearer)
                .header("Content-Type", "application/json")
                .send("{}"),
        };
        let mut response = match result {
            Ok(response) => response,
            Err(error) if attempt < 2 => {
                log::info!("spotify web: {error}, trying again");
                core::pause(Duration::from_millis(600));
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let retry = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("-")
                .to_owned();
            log::warn!(
                "spotify web: {} → {status} (retry-after {retry})",
                url.split('?').next().unwrap_or(&url)
            );
        }
        match status {
            200..=299 => {
                let text = response.body_mut().read_to_string().unwrap_or_default();
                if text.trim().is_empty() {
                    return Ok(Value::Null);
                }
                return Ok(serde_json::from_str(&text)?);
            }
            401 if attempt == 0 => token = core::refresh_now()?,
            429 => {
                let wait = response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(2);
                // Spotify asks to wait longer than makes sense here: say so instead of waiting.
                if wait > 30 {
                    bail!(
                        "Spotify ha limitato le richieste per ora (riprova tra {} min)",
                        wait.div_ceil(60)
                    );
                }
                core::pause(Duration::from_secs(wait.max(1)));
            }
            500..=599 => core::pause(Duration::from_millis(800)),
            _ => {
                let text = response.body_mut().read_to_string().unwrap_or_default();
                let message = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
                    .unwrap_or(text);
                bail!(HttpError { status, message });
            }
        }
    }
    Err(anyhow!("Spotify non risponde, riprova tra poco"))
}

#[derive(Debug)]
struct HttpError {
    status: u16,
    message: String,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Spotify ha risposto {}: {}", self.status, self.message)
    }
}

impl std::error::Error for HttpError {}

fn status_of(error: &anyhow::Error) -> Option<u16> {
    error.downcast_ref::<HttpError>().map(|e| e.status)
}

fn get(url: &str) -> anyhow::Result<Value> {
    call(Method::Get, url)
}

/// Follows a paged listing: `f` gets every item, `at` says where the page sits in the answer
/// (`&[]` for the top, `&["artists"]` for /me/following).
fn pages(first: &str, at: &[&str], mut f: impl FnMut(&Value)) -> anyhow::Result<()> {
    let mut url = Some(first.to_owned());
    let mut guard = 0;
    while let Some(next) = url.take() {
        let mut page = get(&next)?;
        for key in at {
            page = page[*key].take();
        }
        if let Some(items) = page["items"].as_array() {
            items.iter().for_each(&mut f);
        }
        url = page["next"].as_str().map(str::to_owned);
        guard += 1;
        if guard > 400 {
            break;
        }
    }
    Ok(())
}

pub fn encode(text: &str) -> String {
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

// Reading the answers --------------------------------------------------------------------------

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// The image closest to `size` pixels wide, and the biggest.
fn images(v: &Value, size: i64) -> (Option<String>, Option<String>) {
    let Some(list) = v.as_array().filter(|l| !l.is_empty()) else {
        return (None, None);
    };
    let width = |i: &Value| i["width"].as_i64().unwrap_or(size);
    let near = list
        .iter()
        .min_by_key(|i| (width(i) - size).abs())
        .and_then(|i| i["url"].as_str())
        .map(str::to_owned);
    let big = list
        .iter()
        .max_by_key(|i| width(i))
        .and_then(|i| i["url"].as_str())
        .map(str::to_owned);
    (near, big)
}

/// A track object. `album` stands in for the album when the track comes from an album's
/// listing (those tracks don't repeat it).
pub fn parse_track(v: &Value, album: Option<&SpAlbum>) -> Option<SpTrack> {
    let id = v["id"].as_str()?.to_owned();
    if v["type"].as_str().is_some_and(|t| t != "track") || v["is_local"].as_bool() == Some(true) {
        return None;
    }
    let artists = v["artists"].as_array().cloned().unwrap_or_default();
    let (image, image_large) = match album {
        Some(a) if v["album"].is_null() => (a.image.clone(), a.image.clone()),
        _ => images(&v["album"]["images"], 300),
    };
    Some(SpTrack {
        id,
        title: text(&v["name"]),
        artists: artists.iter().map(|a| text(&a["name"])).collect(),
        artist_ids: artists.iter().map(|a| text(&a["id"])).collect(),
        album: match album {
            Some(a) if v["album"].is_null() => a.name.clone(),
            _ => text(&v["album"]["name"]),
        },
        album_id: match album {
            Some(a) if v["album"].is_null() => a.id.clone(),
            _ => text(&v["album"]["id"]),
        },
        duration_ms: v["duration_ms"].as_u64().unwrap_or(0),
        image,
        image_large,
        number: v["track_number"].as_u64().unwrap_or(0) as u32,
    })
}

pub fn parse_album(v: &Value) -> Option<SpAlbum> {
    let id = v["id"].as_str()?.to_owned();
    Some(SpAlbum {
        id,
        name: text(&v["name"]),
        artists: v["artists"]
            .as_array()
            .map(|a| a.iter().map(|x| text(&x["name"])).collect())
            .unwrap_or_default(),
        image: images(&v["images"], 300).0,
        year: text(&v["release_date"]).chars().take(4).collect(),
        tracks: Vec::new(),
    })
}

pub fn parse_artist(v: &Value) -> Option<SpArtist> {
    Some(SpArtist {
        id: v["id"].as_str()?.to_owned(),
        name: text(&v["name"]),
        image: images(&v["images"], 300).0,
    })
}

pub fn parse_playlist(v: &Value) -> Option<SpPlaylist> {
    let id = v["id"].as_str()?.to_owned();
    let total = v["tracks"]["total"]
        .as_u64()
        .or_else(|| v["items"]["total"].as_u64())
        .unwrap_or(0) as usize;
    Some(SpPlaylist {
        id,
        name: text(&v["name"]),
        owner: v["owner"]["display_name"]
            .as_str()
            .or_else(|| v["owner"]["id"].as_str())
            .unwrap_or_default()
            .to_owned(),
        image: images(&v["images"], 300).0,
        total,
        snapshot: text(&v["snapshot_id"]),
        tracks: Vec::new(),
        loaded: false,
    })
}

/// A playlist entry: the track sits under "track" (or "item" in the newer API).
fn entry_track(item: &Value) -> Option<SpTrack> {
    let inner = if item["track"].is_object() {
        &item["track"]
    } else {
        &item["item"]
    };
    parse_track(inner, None)
}

/// The tracks of an album object (paged when the album is long).
fn album_tracks(v: &Value, album: &SpAlbum) -> anyhow::Result<Vec<SpTrack>> {
    let mut out: Vec<SpTrack> = v["tracks"]["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|t| parse_track(t, Some(album)))
                .collect()
        })
        .unwrap_or_default();
    if let Some(next) = v["tracks"]["next"].as_str() {
        pages(next, &[], |t| out.extend(parse_track(t, Some(album))))?;
    }
    Ok(out)
}

// Calls --------------------------------------------------------------------------------------

pub struct Me {
    pub user: User,
    pub product: String,
}

pub fn me() -> anyhow::Result<Me> {
    let v = get("/me")?;
    let product = match v["product"].as_str() {
        Some(p) => p.to_owned(),
        // Not stated: let the session decide.
        None => "premium".to_owned(),
    };
    Ok(Me {
        user: User {
            id: text(&v["id"]),
            name: v["display_name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| text(&v["id"])),
        },
        product,
    })
}

/// Liked songs, playlists, saved albums and followed artists.
pub fn sync_library() -> anyhow::Result<()> {
    // Liked songs: the first page shows at once, the rest follows.
    let mut liked = Vec::new();
    let mut tracks = Vec::new();
    let mut first = true;
    let mut url = Some("/me/tracks?limit=50".to_owned());
    while let Some(next) = url.take() {
        let page = get(&next)?;
        for item in page["items"].as_array().into_iter().flatten() {
            if let Some(track) = parse_track(&item["track"], None) {
                liked.push(track.id.clone());
                tracks.push(track);
            }
        }
        url = page["next"].as_str().map(str::to_owned);
        if first || url.is_none() {
            first = false;
            let (l, t) = (liked.clone(), std::mem::take(&mut tracks));
            let complete = url.is_none();
            catalog::update(|c| {
                t.into_iter().for_each(|t| c.add_track(t));
                // Until the whole list is in, keep the old tail after the new head.
                if complete {
                    c.liked = l;
                } else {
                    let mut merged = l.clone();
                    merged.extend(c.liked.iter().filter(|id| !l.contains(id)).cloned());
                    c.liked = merged;
                }
            });
        }
    }

    let mut playlists = Vec::new();
    pages("/me/playlists?limit=50", &[], |v| {
        playlists.extend(parse_playlist(v))
    })?;
    catalog::update(|c| {
        let old = std::mem::take(&mut c.playlists);
        c.playlists = playlists
            .into_iter()
            .map(|mut p| {
                if let Some(o) = old.iter().find(|o| o.id == p.id) {
                    p.tracks = o.tracks.clone();
                    p.loaded = o.loaded && o.snapshot == p.snapshot;
                }
                p
            })
            .collect();
    });

    let mut saved = Vec::new();
    let mut albums = Vec::new();
    let mut album_list_tracks = Vec::new();
    pages("/me/albums?limit=50", &[], |item| {
        if let Some(mut album) = parse_album(&item["album"]) {
            if let Ok(list) = album_tracks(&item["album"], &album) {
                album.tracks = list.iter().map(|t| t.id.clone()).collect();
                album_list_tracks.extend(list);
            }
            saved.push(album.id.clone());
            albums.push(album);
        }
    })?;
    catalog::update(|c| {
        album_list_tracks.into_iter().for_each(|t| c.add_track(t));
        albums.into_iter().for_each(|a| c.add_album(a));
        c.saved_albums = saved;
    });

    let mut followed = Vec::new();
    let mut artists = Vec::new();
    pages("/me/following?type=artist&limit=50", &["artists"], |v| {
        if let Some(artist) = parse_artist(v) {
            followed.push(artist.id.clone());
            artists.push(artist);
        }
    })?;
    catalog::update(|c| {
        artists.into_iter().for_each(|a| c.add_artist(a));
        c.followed = followed;
    });
    Ok(())
}

pub fn load_playlist(id: &str) -> anyhow::Result<()> {
    let mut tracks = Vec::new();
    let fields = "&fields=next,items(track(id,name,type,is_local,duration_ms,track_number,artists(id,name),album(id,name,images)))";
    let result = pages(
        &format!("/playlists/{id}/tracks?limit=100{fields}"),
        &[],
        |item| tracks.extend(entry_track(item)),
    );
    if let Err(error) = result {
        // The newer address, where the old one is closed.
        if matches!(status_of(&error), Some(403 | 404 | 410)) {
            tracks.clear();
            pages(&format!("/playlists/{id}/items?limit=100"), &[], |item| {
                tracks.extend(entry_track(item))
            })?;
        } else {
            return Err(error);
        }
    }
    catalog::update(|c| {
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        tracks.into_iter().for_each(|t| c.add_track(t));
        if let Some(p) = c.playlist_mut(id) {
            p.total = ids.len();
            p.tracks = ids;
            p.loaded = true;
        }
    });
    Ok(())
}

/// A playlist from search that isn't among the user's: fetched with its header.
pub fn load_other_playlist(id: &str) -> anyhow::Result<()> {
    let v = get(&format!(
        "/playlists/{id}?fields=id,name,owner,images,snapshot_id,tracks.total"
    ))?;
    if let Some(p) = parse_playlist(&v) {
        catalog::update(|c| {
            if c.playlist(id).is_none() {
                c.found_playlists.insert(p.id.clone(), p);
            }
        });
    }
    load_playlist(id)
}

pub fn load_album(id: &str) -> anyhow::Result<()> {
    let v = get(&format!("/albums/{id}"))?;
    let Some(mut album) = parse_album(&v) else {
        bail!("album non trovato");
    };
    let tracks = album_tracks(&v, &album)?;
    album.tracks = tracks.iter().map(|t| t.id.clone()).collect();
    catalog::update(|c| {
        tracks.into_iter().for_each(|t| c.add_track(t));
        c.add_album(album);
    });
    Ok(())
}

pub fn load_artist(id: &str) -> anyhow::Result<()> {
    let artist = parse_artist(&get(&format!("/artists/{id}"))?);
    // Popular tracks: not every account may see them; the albums are enough then.
    let top: Vec<SpTrack> = match get(&format!("/artists/{id}/top-tracks?market=from_token")) {
        Ok(v) => v["tracks"]
            .as_array()
            .map(|l| l.iter().filter_map(|t| parse_track(t, None)).collect())
            .unwrap_or_default(),
        Err(error) => {
            log::info!("spotify top tracks: {error}");
            Vec::new()
        }
    };
    let mut albums = Vec::new();
    get(&format!(
        "/artists/{id}/albums?include_groups=album,single&limit=50"
    ))?["items"]
        .as_array()
        .into_iter()
        .flatten()
        .for_each(|a| albums.extend(parse_album(a)));
    catalog::update(|c| {
        if let Some(a) = artist {
            c.add_artist(a);
        }
        let page = ArtistPage {
            top: top.iter().map(|t| t.id.clone()).collect(),
            albums: albums.iter().map(|a| a.id.clone()).collect(),
        };
        top.into_iter().for_each(|t| c.add_track(t));
        albums.into_iter().for_each(|a| c.add_album(a));
        c.artist_pages.insert(id.to_owned(), page);
    });
    Ok(())
}

pub fn search(query: &str) -> anyhow::Result<Found> {
    let v = get(&format!(
        "/search?q={}&type=track,album,artist,playlist&limit=10",
        encode(query)
    ))?;
    let tracks: Vec<SpTrack> = v["tracks"]["items"]
        .as_array()
        .map(|l| l.iter().filter_map(|t| parse_track(t, None)).collect())
        .unwrap_or_default();
    let albums: Vec<SpAlbum> = v["albums"]["items"]
        .as_array()
        .map(|l| l.iter().filter_map(parse_album).collect())
        .unwrap_or_default();
    let artists: Vec<SpArtist> = v["artists"]["items"]
        .as_array()
        .map(|l| l.iter().filter_map(parse_artist).collect())
        .unwrap_or_default();
    let playlists: Vec<SpPlaylist> = v["playlists"]["items"]
        .as_array()
        .map(|l| l.iter().filter_map(parse_playlist).collect())
        .unwrap_or_default();
    let found = Found {
        query: query.to_owned(),
        tracks: tracks.iter().map(|t| t.id.clone()).collect(),
        albums: albums.iter().map(|a| a.id.clone()).collect(),
        artists: artists.iter().map(|a| a.id.clone()).collect(),
        playlists: playlists.iter().map(|p| p.id.clone()).collect(),
    };
    catalog::update(|c| {
        tracks.into_iter().for_each(|t| c.add_track(t));
        albums.into_iter().for_each(|a| c.add_album(a));
        artists.into_iter().for_each(|a| c.add_artist(a));
        for p in playlists {
            if c.playlist(&p.id).is_none() {
                c.found_playlists.insert(p.id.clone(), p);
            }
        }
    });
    Ok(found)
}

pub fn set_liked(id: &str, liked: bool) -> anyhow::Result<()> {
    let method = || if liked { Method::Put } else { Method::Delete };
    match call(method(), &format!("/me/tracks?ids={id}")) {
        Ok(_) => Ok(()),
        Err(error) if matches!(status_of(&error), Some(403 | 404 | 410)) => {
            call(method(), &format!("/me/library?uris=spotify:track:{id}")).map(|_| ())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_track() {
        let v: Value = serde_json::from_str(
            r#"{"id":"t1","type":"track","name":"Linea gialla","duration_ms":201000,"track_number":3,
                "artists":[{"id":"a1","name":"I Pendolari"},{"id":"a2","name":"Mira Costa"}],
                "album":{"id":"al","name":"Linea gialla","images":[
                    {"url":"big","width":640},{"url":"mid","width":300},{"url":"small","width":64}]}}"#,
        )
        .unwrap();
        let t = parse_track(&v, None).unwrap();
        assert_eq!(t.artists, vec!["I Pendolari", "Mira Costa"]);
        assert_eq!(t.image.as_deref(), Some("mid"));
        assert_eq!(t.image_large.as_deref(), Some("big"));
        assert_eq!(t.number, 3);
        // Local files and episodes in a playlist are left out.
        let local: Value = serde_json::from_str(r#"{"id":null,"is_local":true}"#).unwrap();
        assert!(parse_track(&local, None).is_none());
    }

    #[test]
    fn album_listings_lend_the_album_to_their_tracks() {
        let album = SpAlbum {
            id: "al".into(),
            name: "Campi".into(),
            image: Some("cover".into()),
            ..Default::default()
        };
        let v: Value = serde_json::from_str(
            r#"{"id":"t","type":"track","name":"Campi","artists":[{"id":"a","name":"Orsa Minore"}]}"#,
        )
        .unwrap();
        let t = parse_track(&v, Some(&album)).unwrap();
        assert_eq!(t.album, "Campi");
        assert_eq!(t.image.as_deref(), Some("cover"));
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(encode("città d'oro"), "citt%C3%A0%20d%27oro");
    }
}
