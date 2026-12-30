//! Spotify's Home for the account ("casita", the rows the Spotify app opens on) and the full
//! search ("searchview": tracks, albums, artists and playlists), through the same internal
//! services the Spotify app uses. The messages are read by hand; their field numbers follow
//! Sonora's notes (github.com/sonorahq/sonora, crates/spotifyapis/src/proto, GPL-3.0-or-later).

use std::collections::HashSet;

use anyhow::anyhow;
use librespot_core::Session;
use librespot_protocol::extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery};
use librespot_protocol::extension_kind::ExtensionKind;
use librespot_protocol::metadata as proto;
use protobuf::{EnumOrUnknown, Message};

use super::catalog::{self, HomeShelf, SpAlbum, SpArtist, SpPlaylist};
use super::internal::wire::{Value, fields};
use super::internal::{encode, learn_tracks, pick, run};
use super::{Found, core};
use crate::i18n::Language;

/// Extended metadata kind with a playlist's name, owner and picture (Spotify's ListMetadataV2).
const LIST_METADATA_V2: i32 = 205;

fn bytes_of(data: &[u8], field: u32) -> impl Iterator<Item = &[u8]> {
    fields(data).into_iter().filter_map(move |(f, v)| match v {
        Value::Bytes(b) if f == field => Some(b),
        _ => None,
    })
}

fn first(data: &[u8], field: u32) -> Option<&[u8]> {
    bytes_of(data, field).next()
}

fn text(data: &[u8], field: u32) -> String {
    first(data, field)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

/// For what a person reads: in the interface's language.
fn headers() -> http::HeaderMap {
    headers_in(crate::i18n::current())
}

fn headers_in(language: Language) -> http::HeaderMap {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "Accept",
        http::HeaderValue::from_static("application/x-protobuf"),
    );
    // Search refuses requests that don't say which platform they come from.
    headers.insert("app-platform", http::HeaderValue::from_static("Linux"));
    headers.insert(
        "Accept-Language",
        http::HeaderValue::from_static(language.code()),
    );
    headers
}

async fn get(session: &Session, path: &str) -> anyhow::Result<bytes::Bytes> {
    Ok(session
        .spclient()
        .request(&http::Method::GET, path, Some(headers()), None)
        .await?)
}

/// A heading's text: plain, with a description, or a template filled with names ("Più
/// ascoltati di {0}").
fn heading(data: &[u8]) -> String {
    if let Some(plain) = first(data, 2) {
        return text(plain, 1);
    }
    if let Some(enriched) = first(data, 3) {
        let template = text(enriched, 1);
        return bytes_of(enriched, 2)
            .enumerate()
            .fold(template, |out, (i, entity)| {
                out.replace(&format!("{{{i}}}"), &text(entity, 1))
            });
    }
    if let Some(described) = first(data, 5) {
        return text(described, 1);
    }
    first(data, 6).map(|h| text(h, 1)).unwrap_or_default()
}

/// The URIs of a shelf, in order.
fn shelf_items(shelf: &[u8]) -> Vec<String> {
    first(shelf, 2)
        .and_then(|provided| first(provided, 1))
        .map(|items| {
            bytes_of(items, 1)
                .map(|item| text(item, 1))
                .filter(|uri| uri.starts_with("spotify:"))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_home(data: &[u8]) -> Vec<HomeShelf> {
    let Some(structure) = first(data, 1) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for section in bytes_of(structure, 1) {
        if let Some(shortcuts) = first(section, 2) {
            let items = shelf_items(shortcuts);
            if !items.is_empty() {
                out.push(HomeShelf {
                    title: String::new(),
                    key: String::new(),
                    items,
                    shortcuts: true,
                });
            }
        }
        if let Some(shelf) = first(section, 3) {
            let items = shelf_items(shelf);
            if !items.is_empty() {
                out.push(HomeShelf {
                    title: first(shelf, 1).map(heading).unwrap_or_default(),
                    key: String::new(),
                    items,
                    shortcuts: false,
                });
            }
        }
        if let Some(single) = first(section, 12)
            && let Some(item) = first(single, 2)
        {
            let uri = text(item, 1);
            if uri.starts_with("spotify:") {
                out.push(HomeShelf {
                    title: first(single, 1).map(heading).unwrap_or_default(),
                    key: String::new(),
                    items: vec![uri],
                    shortcuts: false,
                });
            }
        }
    }
    out
}

/// Gives the rows the titles they have in another language: the same row is the one with the same
/// things in it, or in the same place with the most of them.
fn name_shelves(shelves: &mut [HomeShelf], translated: Vec<HomeShelf>) {
    for (i, shelf) in shelves.iter_mut().enumerate() {
        let same = translated
            .iter()
            .find(|t| t.items == shelf.items)
            .or_else(|| {
                translated.get(i).filter(|t| {
                    let shared = t.items.iter().filter(|i| shelf.items.contains(i)).count();
                    shared * 2 > shelf.items.len()
                })
            });
        if let Some(same) = same
            && !same.title.is_empty()
        {
            shelf.title = same.title.clone();
        }
    }
}

/// `spotify:image:<hex>` and `spotify:mosaic:a:b:c:d` as addresses that can be downloaded.
fn image_address(address: &str) -> Option<String> {
    let hex = |id: &str| id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit());
    if let Some(ids) = address.strip_prefix("spotify:mosaic:") {
        let ids: Vec<&str> = ids.split(':').collect();
        return (ids.len() == 4 && ids.iter().all(|i| hex(i)))
            .then(|| format!("https://mosaic.scdn.co/300/{}", ids.concat()));
    }
    if let Some(id) = address.strip_prefix("spotify:image:") {
        return hex(id).then(|| format!("https://i.scdn.co/image/{id}"));
    }
    address.starts_with("https://").then(|| address.to_owned())
}

/// Names and pictures for albums, artists and playlists, put in the catalog.
async fn learn_cards(session: &Session, uris: &[String]) -> anyhow::Result<()> {
    let (known_albums, known_artists, known_lists): (
        HashSet<String>,
        HashSet<String>,
        HashSet<String>,
    ) = {
        let c = catalog::catalog().read().map_err(|_| anyhow!("catalogo"))?;
        (
            c.albums.keys().cloned().collect(),
            c.artists
                .values()
                .filter(|a| a.image.is_some())
                .map(|a| a.id.clone())
                .collect(),
            // Playlists already known with a picture; those without one are asked again.
            c.playlists
                .iter()
                .chain(c.found_playlists.values())
                .filter(|p| p.image.is_some())
                .map(|p| p.id.clone())
                .collect(),
        )
    };
    let mut queries = Vec::new();
    let mut tracks = Vec::new();
    for uri in uris {
        let mut parts = uri.splitn(3, ':').skip(1);
        let (Some(kind), Some(id)) = (parts.next(), parts.next()) else {
            continue;
        };
        let wanted = match kind {
            "album" if !known_albums.contains(id) => ExtensionKind::ALBUM_V4 as i32,
            "artist" if !known_artists.contains(id) => ExtensionKind::ARTIST_V4 as i32,
            "playlist" if !known_lists.contains(id) => LIST_METADATA_V2,
            "track" => {
                tracks.push(id.to_owned());
                continue;
            }
            _ => continue,
        };
        queries.push((uri.clone(), wanted));
    }
    learn_tracks(session, &tracks).await?;
    let mut albums = Vec::new();
    let mut artists = Vec::new();
    let mut lists = Vec::new();
    for chunk in queries.chunks(150) {
        let request = BatchedEntityRequest {
            entity_request: chunk
                .iter()
                .map(|(uri, kind)| EntityRequest {
                    entity_uri: uri.clone(),
                    query: vec![ExtensionQuery {
                        extension_kind: EnumOrUnknown::from_i32(*kind),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let response = session.spclient().get_extended_metadata(request).await?;
        for array in &response.extended_metadata {
            for data in &array.extension_data {
                let Some(any) = data.extension_data.as_ref() else {
                    continue;
                };
                let uri = data.entity_uri.as_str();
                if let Some(id) = uri.strip_prefix("spotify:album:") {
                    if let Ok(album) = proto::Album::parse_from_bytes(&any.value) {
                        let mut images = album
                            .cover_group
                            .as_ref()
                            .map(|g| g.image.clone())
                            .unwrap_or_default();
                        if images.is_empty() {
                            images = album.cover.clone();
                        }
                        albums.push(SpAlbum {
                            id: id.to_owned(),
                            name: album.name.clone().unwrap_or_default(),
                            artists: album
                                .artist
                                .iter()
                                .map(|a| a.name.clone().unwrap_or_default())
                                .collect(),
                            artist_ids: album
                                .artist
                                .iter()
                                .filter_map(|a| a.gid.as_deref().and_then(super::internal::base62))
                                .collect(),
                            image: pick(&images).0,
                            year: album
                                .date
                                .as_ref()
                                .and_then(|d| d.year)
                                .map(|y| y.to_string())
                                .unwrap_or_default(),
                            tracks: Vec::new(),
                        });
                    }
                } else if let Some(id) = uri.strip_prefix("spotify:artist:") {
                    if let Ok(artist) = proto::Artist::parse_from_bytes(&any.value) {
                        let mut images = artist
                            .portrait_group
                            .as_ref()
                            .map(|g| g.image.clone())
                            .unwrap_or_default();
                        if images.is_empty() {
                            images = artist.portrait.clone();
                        }
                        artists.push(SpArtist {
                            id: id.to_owned(),
                            name: artist.name.clone().unwrap_or_default(),
                            image: pick(&images).0,
                        });
                    }
                } else if let Some(id) = uri.strip_prefix("spotify:playlist:") {
                    // Attributes: name 3, owner 7, picture 20, picture sizes 21.
                    let value = &any.value;
                    let name = text(value, 3);
                    if name.is_empty() {
                        continue;
                    }
                    let sizes: Vec<(String, String)> = first(value, 21)
                        .map(|s| {
                            bytes_of(s, 1)
                                .map(|size| (text(size, 1), text(size, 2)))
                                .collect()
                        })
                        .unwrap_or_default();
                    let image = ["default", "large", "xlarge", "small"]
                        .iter()
                        .find_map(|target| {
                            sizes
                                .iter()
                                .filter(|(t, _)| t == target)
                                .find_map(|(_, url)| image_address(url))
                        })
                        .or_else(|| sizes.iter().find_map(|(_, url)| image_address(url)))
                        .or_else(|| {
                            let picture = first(value, 20)?;
                            match std::str::from_utf8(picture) {
                                Ok(link) if link.starts_with("spotify:") => image_address(link),
                                _ if picture.len() == 20 => Some(format!(
                                    "https://i.scdn.co/image/{}",
                                    picture
                                        .iter()
                                        .map(|b| format!("{b:02x}"))
                                        .collect::<String>()
                                )),
                                _ => None,
                            }
                        });
                    let owner = text(value, 7);
                    lists.push(SpPlaylist {
                        id: id.to_owned(),
                        name,
                        owner: if owner == "spotify" {
                            "Spotify".into()
                        } else {
                            owner
                        },
                        image,
                        ..Default::default()
                    });
                }
            }
        }
    }
    catalog::update(|c| {
        for album in albums {
            c.add_album(album);
        }
        for artist in artists {
            c.add_artist(artist);
        }
        for list in lists {
            match c.playlist_mut(&list.id) {
                Some(known) => {
                    if known.image.is_none() {
                        known.image = list.image;
                    }
                }
                None => {
                    c.found_playlists.insert(list.id.clone(), list);
                }
            }
        }
    });
    Ok(())
}

/// When the user last played each playlist, as Spotify recorded it (the "Recenti" order of the
/// Spotify app). Kept with LumiFi's own record: the later of the two wins.
async fn recently_played(session: &Session) -> anyhow::Result<Vec<(String, i64)>> {
    let path = format!(
        "/recently-played/v3/user/{}/recently-played?format=json&offset=0&limit=50&filter=default%2Ccollection-new-episodes",
        encode(&session.username())
    );
    let mut headers = http::HeaderMap::new();
    headers.insert("Accept", http::HeaderValue::from_static("application/json"));
    let data = session
        .spclient()
        .request(&http::Method::GET, &path, Some(headers), None)
        .await?;
    let json: serde_json::Value = serde_json::from_slice(&data)?;
    Ok(json["playContexts"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|c| {
                    let id = c["uri"].as_str()?.strip_prefix("spotify:playlist:")?;
                    let at = c["lastPlayedTime"].as_i64()?;
                    Some((id.to_owned(), at))
                })
                .collect()
        })
        .unwrap_or_default())
}

/// The display names of the playlists' owners ("Leonardo" instead of "leonegrivalori"), from
/// their public profiles. Each owner is asked once.
async fn learn_owners(session: &Session) {
    let wanted: Vec<String> = match catalog::catalog().read() {
        Ok(c) => {
            let mut wanted: Vec<String> = c
                .playlists
                .iter()
                .chain(c.found_playlists.values())
                .map(|p| p.owner.clone())
                .filter(|o| {
                    !o.is_empty()
                        && !o.eq_ignore_ascii_case("spotify")
                        && !catalog::is_a_name(o)
                        && !c.owners.contains_key(o)
                })
                .collect();
            wanted.sort();
            wanted.dedup();
            wanted.truncate(60);
            wanted
        }
        Err(_) => return,
    };
    let mut names = Vec::new();
    for owner in wanted {
        let path = format!(
            "/user-profile-view/v3/profile/{}?playlist_limit=0&artist_limit=0&episode_limit=0",
            encode(&owner)
        );
        let mut headers = http::HeaderMap::new();
        headers.insert("Accept", http::HeaderValue::from_static("application/json"));
        let name = match session
            .spclient()
            .request(&http::Method::GET, &path, Some(headers), None)
            .await
        {
            Ok(data) => serde_json::from_slice::<serde_json::Value>(&data)
                .ok()
                .and_then(|j| j["name"].as_str().map(str::to_owned))
                .unwrap_or_default(),
            Err(error) => {
                log::warn!("spotify profile {owner}: {error:#}");
                String::new()
            }
        };
        names.push((owner, name));
    }
    if !names.is_empty() {
        catalog::update(|c| c.owners.extend(names));
    }
}

/// A user's public profile and playlists, for their page.
pub fn load_user(username: &str) -> anyhow::Result<()> {
    let session = super::core::session()?;
    let path = format!(
        "/user-profile-view/v3/profile/{}?playlist_limit=50&artist_limit=20&episode_limit=0",
        encode(username)
    );
    let mut headers = http::HeaderMap::new();
    headers.insert("Accept", http::HeaderValue::from_static("application/json"));
    let answer = run(async {
        session
            .spclient()
            .request(&http::Method::GET, &path, Some(headers), None)
            .await
            .map_err(anyhow::Error::from)
    });
    let json: serde_json::Value = match answer {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(error) => {
            // Spotify has no such profile: say so on the page rather than wait forever.
            if format!("{error:#}").contains("404") {
                catalog::update(|c| {
                    c.user_pages.insert(
                        username.to_owned(),
                        catalog::UserPage {
                            missing: true,
                            ..Default::default()
                        },
                    );
                });
                return Ok(());
            }
            return Err(error);
        }
    };
    if let Some(keys) = json
        .as_object()
        .map(|o| o.keys().cloned().collect::<Vec<_>>())
    {
        log::debug!("spotify user {username}: profile has {keys:?}");
    }
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let image = |v: &serde_json::Value| {
        v.as_str()
            .filter(|u| u.starts_with("http"))
            .map(str::to_owned)
    };
    let mut playlists = Vec::new();
    let mut found = Vec::new();
    for p in json["public_playlists"].as_array().into_iter().flatten() {
        let Some(id) = p["uri"]
            .as_str()
            .and_then(|u| u.strip_prefix("spotify:playlist:"))
        else {
            continue;
        };
        playlists.push(id.to_owned());
        found.push(SpPlaylist {
            id: id.to_owned(),
            name: text(&p["name"]),
            owner: p["owner_uri"]
                .as_str()
                .and_then(|u| u.strip_prefix("spotify:user:"))
                .unwrap_or(username)
                .to_owned(),
            image: image(&p["image_url"]),
            ..Default::default()
        });
    }
    let mut recent_artists = Vec::new();
    let mut artists = Vec::new();
    for a in json["recently_played_artists"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(id) = a["uri"]
            .as_str()
            .and_then(|u| u.strip_prefix("spotify:artist:"))
        else {
            continue;
        };
        recent_artists.push(id.to_owned());
        artists.push(SpArtist {
            id: id.to_owned(),
            name: text(&a["name"]),
            image: image(&a["image_url"]),
        });
    }
    let page = catalog::UserPage {
        name: text(&json["name"]),
        image: image(&json["image_url"]),
        followers: json["followers_count"].as_u64().unwrap_or_default(),
        following: json["following_count"].as_u64(),
        playlists,
        recent_artists,
        missing: false,
        followed: json["is_following"].as_bool(),
    };
    catalog::update(|c| {
        for a in artists {
            c.add_artist(a);
        }
        for p in found {
            // A playlist already known (the account's own, or opened) keeps what it has.
            if c.playlist(&p.id).is_none() {
                c.found_playlists.insert(p.id.clone(), p);
            }
        }
        if !page.name.is_empty() {
            c.owners.insert(username.to_owned(), page.name.clone());
        }
        c.user_pages.insert(username.to_owned(), page);
    });
    Ok(())
}

/// Who follows `username` (`following` false) or whom they follow (true).
pub fn load_people(username: &str, following: bool) -> anyhow::Result<()> {
    let session = super::core::session()?;
    let kind = if following { "following" } else { "followers" };
    let path = format!("/user-profile-view/v3/profile/{}/{kind}", encode(username));
    let mut headers = http::HeaderMap::new();
    headers.insert("Accept", http::HeaderValue::from_static("application/json"));
    let data = run(async {
        session
            .spclient()
            .request(&http::Method::GET, &path, Some(headers), None)
            .await
            .map_err(anyhow::Error::from)
    })?;
    let json: serde_json::Value = serde_json::from_slice(&data)?;
    let people: Vec<catalog::Person> = json["profiles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let uri = p["uri"].as_str()?.to_owned();
            Some(catalog::Person {
                name: p["name"].as_str().unwrap_or_default().to_owned(),
                image: p["image_url"]
                    .as_str()
                    .filter(|u| u.starts_with("http"))
                    .map(str::to_owned),
                uri,
            })
        })
        .collect();
    log::info!("spotify user {username}: {} {kind}", people.len());
    catalog::update(|c| {
        for p in &people {
            if let Some(user) = p.uri.strip_prefix("spotify:user:")
                && !p.name.is_empty()
            {
                c.owners.insert(user.to_owned(), p.name.clone());
            }
        }
        c.people.insert(format!("{username}/{kind}"), people);
    });
    Ok(())
}

/// Follows `username` on Spotify, or stops following them.
pub fn set_following(username: &str, follow: bool) -> anyhow::Result<()> {
    let session = super::core::session()?;
    let body = serde_json::json!({ "target_uris": [format!("spotify:user:{username}")] });
    let body = serde_json::to_vec(&body)?;
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "Content-Type",
        http::HeaderValue::from_static("application/json"),
    );
    let method = if follow {
        http::Method::POST
    } else {
        http::Method::DELETE
    };
    run(async {
        session
            .spclient()
            .request(
                &method,
                "/socialgraph/v2/following?format=json",
                Some(headers),
                Some(&body),
            )
            .await
            .map_err(anyhow::Error::from)
    })?;
    log::info!(
        "spotify: {} {username}",
        if follow { "following" } else { "unfollowed" }
    );
    Ok(())
}

/// Fetches the account's Home and what is in it.
pub fn load() -> anyhow::Result<()> {
    let session = core::session()?;
    match run(recently_played(&session)) {
        Ok(played) => catalog::update(|c| {
            for (id, at) in played {
                let known = c.played.entry(id).or_insert(0);
                *known = (*known).max(at);
            }
        }),
        Err(error) => log::warn!("spotify recently played: {error:#}"),
    }
    let zone = iana_time_zone::get_timezone().unwrap_or_else(|_| "Europe/Rome".into());
    let shelves = run(async {
        let ask = async |language: Language| -> anyhow::Result<Vec<HomeShelf>> {
            let path = format!(
                "/casita/v1/home/default?timezone={}&locale={}",
                encode(&zone),
                language.code()
            );
            let data = session
                .spclient()
                .request(&http::Method::GET, &path, Some(headers_in(language)), None)
                .await?;
            Ok(parse_home(&data))
        };
        // In Italian, to know the rows by their names, and then in the interface's language.
        let mut shelves = ask(Language::Italian).await?;
        for shelf in &mut shelves {
            shelf.key = shelf.title.clone();
        }
        let language = crate::i18n::current();
        if language != Language::Italian {
            match ask(language).await {
                Ok(translated) => name_shelves(&mut shelves, translated),
                Err(error) => log::warn!("spotify home in {}: {error:#}", language.code()),
            }
        }
        let uris: Vec<String> = shelves
            .iter()
            .flat_map(|s| s.items.iter().cloned())
            .collect();
        learn_cards(&session, &uris).await?;
        learn_owners(&session).await;
        Ok(shelves)
    })?;
    if shelves.is_empty() {
        anyhow::bail!("la Home di Spotify è vuota");
    }
    catalog::update(|c| c.home = shelves);
    Ok(())
}

/// A random id in the form Spotify's apps send with a search.
fn request_id() -> String {
    use std::hash::BuildHasher;
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let random = |salt: u8| std::collections::hash_map::RandomState::new().hash_one((seed, salt));
    let n: u128 = (u128::from(random(1)) << 64) | u128::from(random(2));
    let n = (n & !0x0000_0000_0000_f000_c000_0000_0000_0000)
        | 0x0000_0000_0000_4000_8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        n >> 96,
        (n >> 80) as u16,
        (n >> 64) as u16,
        (n >> 48) as u16,
        n & 0xffff_ffff_ffff
    )
}

async fn search_kind(
    session: &Session,
    query: &str,
    kind: &str,
    limit: usize,
) -> anyhow::Result<Vec<Vec<u8>>> {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = format!(
        "/searchview/v3/search?query={}&entity_types={kind}&limit={limit}&timestamp={millis}&request_id={}",
        encode(query),
        request_id()
    );
    let data = get(session, &path).await?;
    Ok(bytes_of(&data, 1).map(<[u8]>::to_vec).collect())
}

/// Users whose name matches. What the search calls them is not written anywhere: the names it
/// may have are tried until one answers with users, then only that one is asked.
async fn search_people(session: &Session, query: &str) -> Vec<catalog::Person> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    const NAMES: [&str; 4] = ["user_profile", "profile", "user", "users"];
    static KNOWN: AtomicUsize = AtomicUsize::new(usize::MAX);
    let known = KNOWN.load(Ordering::Relaxed);
    for (i, name) in NAMES.iter().enumerate() {
        if known != usize::MAX && known != i {
            continue;
        }
        let hits = match search_kind(session, query, name, 12).await {
            Ok(hits) => hits,
            Err(error) => {
                log::info!("spotify search of people as {name}: {error:#}");
                continue;
            }
        };
        let people: Vec<catalog::Person> = hits
            .iter()
            .filter_map(|hit| {
                let uri = text(hit, 1);
                let name = text(hit, 2);
                (uri.starts_with("spotify:user:") && !name.is_empty()).then(|| catalog::Person {
                    uri,
                    name,
                    image: image_address(&text(hit, 3)),
                })
            })
            .collect();
        if !people.is_empty() {
            if known == usize::MAX {
                log::info!("spotify search: people are \"{name}\"");
                KNOWN.store(i, Ordering::Relaxed);
            }
            return people;
        }
    }
    Vec::new()
}

fn id_of(uri: &str, kind: &str) -> Option<String> {
    uri.strip_prefix(&format!("spotify:{kind}:"))
        .map(str::to_owned)
}

/// Spotify's search, as in the Spotify app: tracks, albums, artists and playlists.
pub fn search(query: &str) -> anyhow::Result<Found> {
    let session = core::session()?;
    // All at once; the tracks' details are fetched as soon as the tracks are found, while the
    // other kinds are still on their way.
    let (tracks, albums, artists, lists, people) = run(async {
        let tracks = async {
            let hits = search_kind(&session, query, "track", 10).await?;
            let ids: Vec<String> = hits
                .iter()
                .filter_map(|hit| id_of(&text(hit, 1), "track"))
                .collect();
            learn_tracks(&session, &ids).await?;
            anyhow::Ok(hits)
        };
        let (t, a, r, p, u) = tokio::join!(
            tracks,
            search_kind(&session, query, "album", 12),
            search_kind(&session, query, "artist", 12),
            search_kind(&session, query, "playlist", 12),
            search_people(&session, query),
        );
        Ok((
            t?,
            a.unwrap_or_default(),
            r.unwrap_or_default(),
            p.unwrap_or_default(),
            u,
        ))
    })?;
    // Hit: uri 1, name 2, image 3, album 6 { artist names 1, year 3 }, playlist 7 { tracks 3, owner 5 }.
    let track_ids: Vec<String> = tracks
        .iter()
        .filter_map(|hit| id_of(&text(hit, 1), "track"))
        .collect();
    let mut found_albums = Vec::new();
    let mut found_artists = Vec::new();
    let mut found_lists = Vec::new();
    for hit in &albums {
        let Some(id) = id_of(&text(hit, 1), "album") else {
            continue;
        };
        let info = first(hit, 6).unwrap_or_default();
        let year = fields(info).into_iter().find_map(|(f, v)| match v {
            Value::Number(n) if f == 3 && n > 0 => Some(n.to_string()),
            _ => None,
        });
        found_albums.push(SpAlbum {
            id,
            name: text(hit, 2),
            artists: vec![text(info, 1)]
                .into_iter()
                .filter(|a| !a.is_empty())
                .collect(),
            image: image_address(&text(hit, 3)),
            year: year.unwrap_or_default(),
            tracks: Vec::new(),
            artist_ids: Vec::new(),
        });
    }
    for hit in &artists {
        let Some(id) = id_of(&text(hit, 1), "artist") else {
            continue;
        };
        found_artists.push(SpArtist {
            id,
            name: text(hit, 2),
            image: image_address(&text(hit, 3)),
        });
    }
    for hit in &lists {
        let Some(id) = id_of(&text(hit, 1), "playlist") else {
            continue;
        };
        let info = first(hit, 7).unwrap_or_default();
        let total = fields(info).into_iter().find_map(|(f, v)| match v {
            Value::Number(n) if f == 3 => Some(n as usize),
            _ => None,
        });
        found_lists.push(SpPlaylist {
            id,
            name: text(hit, 2),
            owner: text(info, 5),
            image: image_address(&text(hit, 3)),
            total: total.unwrap_or(0),
            ..Default::default()
        });
    }
    let result = Found {
        query: query.to_owned(),
        tracks: track_ids,
        albums: found_albums.iter().map(|a| a.id.clone()).collect(),
        artists: found_artists.iter().map(|a| a.id.clone()).collect(),
        playlists: found_lists.iter().map(|p| p.id.clone()).collect(),
        people,
    };
    catalog::update(|c| {
        for album in found_albums {
            if c.album(&album.id).is_none_or(|a| a.image.is_none()) {
                c.add_album(album);
            }
        }
        for artist in found_artists {
            if c.artist(&artist.id).is_none_or(|a| a.image.is_none()) {
                c.add_artist(artist);
            }
        }
        for list in found_lists {
            if c.playlist(&list.id).is_none() {
                c.found_playlists.insert(list.id.clone(), list);
            }
        }
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::super::internal::wire;
    use super::*;

    fn msg(build: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut out = Vec::new();
        build(&mut out);
        out
    }

    #[test]
    fn home_rows_are_read_in_order() {
        let item = |uri: &str| msg(|m| wire::string(m, 1, uri));
        let shelf = |title: &str, uris: &[&str]| {
            let heading = msg(|m| wire::bytes(m, 2, &msg(|t| wire::string(t, 1, title))));
            let items = msg(|m| {
                for uri in uris {
                    wire::bytes(m, 1, &item(uri));
                }
            });
            let provided = msg(|m| wire::bytes(m, 1, &items));
            msg(|m| {
                wire::bytes(m, 1, &heading);
                wire::bytes(m, 2, &provided);
            })
        };
        let structure = msg(|m| {
            wire::bytes(
                m,
                1,
                &msg(|s| wire::bytes(s, 2, &shelf("", &["spotify:album:a"]))),
            );
            wire::bytes(
                m,
                1,
                &msg(|s| wire::bytes(s, 3, &shelf("Per te", &["spotify:playlist:p", "x"]))),
            );
        });
        let home = msg(|m| wire::bytes(m, 1, &structure));
        let shelves = parse_home(&home);
        assert_eq!(shelves.len(), 2);
        assert!(shelves[0].shortcuts);
        assert_eq!(shelves[1].title, "Per te");
        assert_eq!(shelves[1].items, vec!["spotify:playlist:p".to_owned()]);
    }

    #[test]
    fn images_become_addresses() {
        let hex = "ab67616d0000b273".to_owned() + &"0".repeat(24);
        assert_eq!(
            image_address(&format!("spotify:image:{hex}")),
            Some(format!("https://i.scdn.co/image/{hex}"))
        );
        assert_eq!(image_address("spotify:image:zz"), None);
    }
}
