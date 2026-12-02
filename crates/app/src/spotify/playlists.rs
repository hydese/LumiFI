//! Changing Spotify playlists through the playlist service, as the Spotify app does: create,
//! rename, describe, change the cover, make public or private, delete, save someone else's,
//! add, remove and reorder tracks.
//!
//! Each change is a "ListChanges" message (librespot's playlist4 types). Removing and moving
//! name positions, so they are sent against the revision they were read from: Spotify refuses
//! them if the playlist changed in between. The way to call each service follows Sonora's
//! notes (github.com/sonorahq/sonora, crates/spotify/src/APIS.md, GPL-3.0-or-later).

use anyhow::{Context as _, anyhow, bail};
use librespot_core::{Session, SpotifyUri};
use librespot_metadata::{Metadata, Playlist};
use librespot_protocol::playlist4_external::{
    Add, ChangeInfo, CreateListReply, Delta, Item, ItemAttributes, ItemAttributesPartialState,
    ListAttributeKind, ListAttributes, ListAttributesPartialState, ListChanges, Mov, Op, Rem,
    SelectedListContent, SourceInfo, UpdateItemAttributes, UpdateListAttributes, op::Kind,
    source_info::Client,
};
use protobuf::{EnumOrUnknown, Message, MessageField};

use super::{catalog, core};

const PLAYLIST: &str = "/playlist/v2/playlist";
const IMAGE_UPLOAD: &str = "https://image-upload.spotify.com/v4/playlist";

fn run<T>(future: impl std::future::Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    core::runtime().block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(60), future)
            .await
            .map_err(|_| anyhow!("Spotify non risponde"))?
    })
}

fn changes(revision: Option<Vec<u8>>, ops: Vec<Op>) -> ListChanges {
    ListChanges {
        base_revision: revision,
        deltas: vec![Delta {
            ops,
            info: MessageField::some(ChangeInfo {
                source: MessageField::some(SourceInfo {
                    client: Some(EnumOrUnknown::new(Client::CLIENT)),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }],
        want_resulting_revisions: Some(true),
        ..Default::default()
    }
}

fn item(uri: String) -> Item {
    Item {
        uri: Some(uri),
        ..Default::default()
    }
}

fn op(kind: Kind) -> Op {
    Op {
        kind: Some(EnumOrUnknown::new(kind)),
        ..Default::default()
    }
}

fn append(uris: Vec<String>) -> Op {
    Op {
        add: MessageField::some(Add {
            items: uris.into_iter().map(item).collect(),
            add_last: Some(true),
            ..Default::default()
        }),
        ..op(Kind::ADD)
    }
}

fn remove(uri: String, index: i32) -> Op {
    Op {
        rem: MessageField::some(Rem {
            from_index: Some(index),
            length: Some(1),
            items: vec![item(uri)],
            items_as_key: Some(true),
            ..Default::default()
        }),
        ..op(Kind::REM)
    }
}

fn move_one(from: i32, before: i32) -> Op {
    Op {
        mov: MessageField::some(Mov {
            from_index: Some(from),
            length: Some(1),
            to_index: Some(before),
            ..Default::default()
        }),
        ..op(Kind::MOV)
    }
}

fn attributes(values: ListAttributes, clear: Vec<ListAttributeKind>) -> Op {
    Op {
        update_list_attributes: MessageField::some(UpdateListAttributes {
            new_attributes: MessageField::some(ListAttributesPartialState {
                values: MessageField::some(values),
                no_value: clear.into_iter().map(EnumOrUnknown::new).collect(),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..op(Kind::UPDATE_LIST_ATTRIBUTES)
    }
}

fn visibility(index: i32, public: bool) -> Op {
    Op {
        update_item_attributes: MessageField::some(UpdateItemAttributes {
            index: Some(index),
            new_attributes: MessageField::some(ItemAttributesPartialState {
                values: MessageField::some(ItemAttributes {
                    public: Some(public),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..op(Kind::UPDATE_ITEM_ATTRIBUTES)
    }
}

fn headers(session: &Session) -> http::HeaderMap {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "Content-Type",
        http::HeaderValue::from_static("application/x-protobuf"),
    );
    if let Ok(id) = http::HeaderValue::from_str(&session.connection_id())
        && !session.connection_id().is_empty()
    {
        headers.insert("x-spotify-connection-id", id);
    }
    headers
}

async fn write(session: &Session, path: &str, body: &impl Message) -> anyhow::Result<bytes::Bytes> {
    let bytes = body.write_to_bytes()?;
    Ok(session
        .spclient()
        .request(
            &http::Method::POST,
            path,
            Some(headers(session)),
            Some(&bytes),
        )
        .await?)
}

async fn edit(session: &Session, id: &str, body: ListChanges) -> anyhow::Result<()> {
    write(session, &format!("{PLAYLIST}/{id}/changes"), &body).await?;
    Ok(())
}

async fn edit_rootlist(session: &Session, body: ListChanges) -> anyhow::Result<()> {
    let path = format!("/playlist/v2/user/{}/rootlist/changes", session.username());
    write(session, &path, &body).await?;
    Ok(())
}

/// A playlist's items as they are now, with the revision to edit against.
async fn snapshot(session: &Session, id: &str) -> anyhow::Result<(Vec<String>, Vec<u8>)> {
    let uri =
        SpotifyUri::from_uri(&format!("spotify:playlist:{id}")).map_err(|e| anyhow!("{e}"))?;
    let playlist = Playlist::get(session, &uri).await?;
    let items = playlist
        .contents
        .items
        .0
        .iter()
        .map(|item| item.id.to_uri().unwrap_or_default())
        .collect();
    Ok((items, playlist.revision.clone()))
}

/// The library's list of playlists as it is now, with its revision.
async fn rootlist(session: &Session) -> anyhow::Result<(Vec<String>, Vec<u8>)> {
    let bytes = session.spclient().get_rootlist(0, Some(1000)).await?;
    let list = SelectedListContent::parse_from_bytes(&bytes)?;
    let items = list
        .contents
        .as_ref()
        .map(|c| {
            c.items
                .iter()
                .map(|i| i.uri.clone().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default();
    Ok((items, list.revision.clone().unwrap_or_default()))
}

fn position(items: &[String], uri: &str) -> anyhow::Result<i32> {
    let index = items
        .iter()
        .position(|i| i == uri)
        .ok_or_else(|| anyhow!("non trovo il brano nella playlist (forse è cambiata)"))?;
    Ok(i32::try_from(index)?)
}

/// A square JPEG for a playlist cover: at most 640 px and 256 KB, as Spotify wants.
fn cover_jpeg(image: &[u8]) -> anyhow::Result<Vec<u8>> {
    let picture =
        image::load_from_memory(image).context("non è un'immagine che LumiFi sa aprire")?;
    let side = picture.width().min(picture.height());
    let x = (picture.width() - side) / 2;
    let y = (picture.height() - side) / 2;
    let mut square = picture.crop_imm(x, y, side, side);
    if side > 640 {
        square = square.resize_exact(640, 640, image::imageops::FilterType::Lanczos3);
    }
    let rgb = square.to_rgb8();
    for quality in [90u8, 80, 70, 60, 50] {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&rgb)?;
        if out.len() <= 256 * 1024 {
            return Ok(out);
        }
    }
    bail!("l'immagine è troppo grande")
}

/// Uploads a cover and returns the picture id to put in the playlist.
async fn upload_cover(session: &Session, id: &str, image: &[u8]) -> anyhow::Result<Vec<u8>> {
    let jpeg = cover_jpeg(image)?;
    let token = session.login5().auth_token().await?;
    let request = http::Request::post(IMAGE_UPLOAD)
        .header("Authorization", format!("Bearer {}", token.access_token))
        .header("Content-Type", "image/jpeg")
        .header("Accept", "application/json")
        .body(bytes::Bytes::from(jpeg))?;
    let answer = session.http_client().request_body(request).await?;
    let json: serde_json::Value = serde_json::from_slice(&answer)?;
    let upload_token = json["uploadToken"]
        .as_str()
        .ok_or_else(|| anyhow!("Spotify non ha accettato l'immagine"))?
        .to_owned();
    // RegisterPlaylistImageRequest { upload_token = 1 } → { picture = 1 }.
    let mut body = Vec::new();
    super::internal::wire::string(&mut body, 1, &upload_token);
    let reply = session
        .spclient()
        .request(
            &http::Method::POST,
            &format!("{PLAYLIST}/{id}/register-image"),
            Some(headers(session)),
            Some(&body),
        )
        .await?;
    let picture = super::internal::wire::fields(&reply)
        .into_iter()
        .find_map(|(field, value)| match (field, value) {
            (1, super::internal::wire::Value::Bytes(b)) if !b.is_empty() => Some(b.to_vec()),
            _ => None,
        })
        .ok_or_else(|| anyhow!("Spotify non ha registrato la copertina"))?;
    Ok(picture)
}

/// Details to set; `None` leaves a detail as it is.
#[derive(Debug, Clone, Default)]
pub struct Details {
    pub name: Option<String>,
    pub description: Option<String>,
    /// New cover image (any format LumiFi can open).
    pub cover: Option<Vec<u8>>,
    pub public: Option<bool>,
}

/// Creates a playlist in the user's library and returns its id.
pub fn create(details: Details) -> anyhow::Result<String> {
    let session = core::session()?;
    let name = details
        .name
        .clone()
        .unwrap_or_else(|| "Nuova playlist".into());
    let id = run(async {
        let body = changes(
            None,
            vec![attributes(
                ListAttributes {
                    name: Some(name.clone()),
                    ..Default::default()
                },
                Vec::new(),
            )],
        );
        let reply = write(&session, PLAYLIST, &body).await?;
        let reply = CreateListReply::parse_from_bytes(&reply)?;
        let id = reply
            .uri
            .as_deref()
            .and_then(|u| u.strip_prefix("spotify:playlist:"))
            .filter(|id| !id.is_empty())
            .ok_or_else(|| anyhow!("Spotify non ha creato la playlist"))?
            .to_owned();
        // Into the library, at the top as Spotify does.
        let mut add = append(vec![format!("spotify:playlist:{id}")]);
        if let Some(a) = add.add.as_mut() {
            a.add_last = None;
            a.add_first = Some(true);
        }
        edit_rootlist(&session, changes(None, vec![add])).await?;
        Ok(id)
    })?;
    catalog::update(|c| {
        c.playlists.insert(
            0,
            catalog::SpPlaylist {
                id: id.clone(),
                name: name.clone(),
                owner: session.username(),
                loaded: true,
                editable: true,
                ..Default::default()
            },
        );
    });
    let rest = Details {
        name: None,
        ..details
    };
    if rest.description.is_some() || rest.cover.is_some() || rest.public.is_some() {
        edit_details(&id, rest)?;
    }
    Ok(id)
}

/// Name, description, cover and visibility.
pub fn edit_details(id: &str, details: Details) -> anyhow::Result<()> {
    let session = core::session()?;
    let picture = match &details.cover {
        Some(image) => Some(run(upload_cover(&session, id, image))?),
        None => None,
    };
    let changes_list = details.name.is_some() || details.description.is_some() || picture.is_some();
    if changes_list {
        let values = ListAttributes {
            name: details.name.clone(),
            description: details.description.clone(),
            picture: picture.clone(),
            ..Default::default()
        };
        // An emptied description is cleared.
        let clear = match &details.description {
            Some(d) if d.is_empty() => vec![ListAttributeKind::LIST_DESCRIPTION],
            _ => Vec::new(),
        };
        run(edit(
            &session,
            id,
            changes(None, vec![attributes(values, clear)]),
        ))?;
    }
    if let Some(public) = details.public {
        run(async {
            let (items, revision) = rootlist(&session).await?;
            let index = position(&items, &format!("spotify:playlist:{id}"))?;
            edit_rootlist(
                &session,
                changes(Some(revision), vec![visibility(index, public)]),
            )
            .await
        })?;
    }
    catalog::update(|c| {
        if let Some(p) = c.playlist_mut(id) {
            if let Some(name) = &details.name {
                p.name = name.clone();
            }
            if let Some(description) = &details.description {
                p.description = description.clone();
            }
            if let Some(public) = details.public {
                p.public = public;
            }
            if let Some(picture) = &picture {
                p.image = Some(format!(
                    "https://i.scdn.co/image/{}",
                    picture
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>()
                ));
            }
        }
    });
    Ok(())
}

/// Takes the playlist out of the library (for the user's own playlists that is deleting it).
pub fn delete(id: &str) -> anyhow::Result<()> {
    let session = core::session()?;
    run(async {
        let (items, revision) = rootlist(&session).await?;
        let uri = format!("spotify:playlist:{id}");
        let index = position(&items, &uri)?;
        edit_rootlist(&session, changes(Some(revision), vec![remove(uri, index)])).await
    })?;
    catalog::update(|c| c.playlists.retain(|p| p.id != id));
    Ok(())
}

/// Saves someone else's playlist in the library.
pub fn follow(id: &str) -> anyhow::Result<()> {
    let session = core::session()?;
    run(edit_rootlist(
        &session,
        changes(None, vec![append(vec![format!("spotify:playlist:{id}")])]),
    ))?;
    catalog::update(|c| {
        if let Some(p) = c.found_playlists.remove(id) {
            c.playlists.insert(0, p);
        }
    });
    Ok(())
}

pub fn add_tracks(id: &str, tracks: &[String]) -> anyhow::Result<()> {
    if tracks.is_empty() {
        return Ok(());
    }
    let session = core::session()?;
    let uris = tracks
        .iter()
        .map(|t| format!("spotify:track:{t}"))
        .collect();
    run(edit(&session, id, changes(None, vec![append(uris)])))?;
    catalog::update(|c| {
        if let Some(p) = c.playlist_mut(id) {
            p.tracks.extend(tracks.iter().cloned());
            p.total = p.tracks.len();
        }
    });
    Ok(())
}

/// Removes the tracks (each where it is now; all occurrences of the ones listed once).
pub fn remove_tracks(id: &str, tracks: &[String]) -> anyhow::Result<()> {
    let session = core::session()?;
    run(async {
        let (items, revision) = snapshot(&session, id).await?;
        // From the end, so the earlier positions stay right.
        let mut ops = Vec::new();
        for (index, uri) in items.iter().enumerate().rev() {
            if let Some(t) = uri.strip_prefix("spotify:track:")
                && tracks.iter().any(|x| x == t)
            {
                ops.push(remove(uri.clone(), i32::try_from(index)?));
            }
        }
        if ops.is_empty() {
            return Ok(());
        }
        edit(&session, id, changes(Some(revision), ops)).await
    })?;
    catalog::update(|c| {
        if let Some(p) = c.playlist_mut(id) {
            p.tracks.retain(|t| !tracks.contains(t));
            p.total = p.tracks.len();
        }
    });
    Ok(())
}

/// Moves the track at `from` so it ends up at `to` (positions in the playlist as shown).
pub fn move_track(id: &str, from: usize, to: usize) -> anyhow::Result<()> {
    if from == to {
        return Ok(());
    }
    let session = core::session()?;
    let shown: Vec<String> = catalog::catalog()
        .read()
        .ok()
        .and_then(|c| c.playlist(id).map(|p| p.tracks.clone()))
        .unwrap_or_default();
    let moved = shown
        .get(from)
        .cloned()
        .ok_or_else(|| anyhow!("brano non trovato"))?;
    run(async {
        let (items, revision) = snapshot(&session, id).await?;
        // The playlist must still be the one on screen.
        let tracks: Vec<&str> = items
            .iter()
            .filter_map(|u| u.strip_prefix("spotify:track:"))
            .collect();
        if tracks != shown.iter().map(String::as_str).collect::<Vec<_>>() {
            bail!("la playlist è cambiata su Spotify: riaprila e riprova");
        }
        let from_index = position(&items, &format!("spotify:track:{moved}"))?;
        // Spotify's index is "before which item, counted before the move".
        let before = if to > from { to + 1 } else { to };
        let before = i32::try_from(before.min(items.len()))?;
        edit(
            &session,
            id,
            changes(Some(revision), vec![move_one(from_index, before)]),
        )
        .await
    })?;
    catalog::update(|c| {
        if let Some(p) = c.playlist_mut(id)
            && from < p.tracks.len()
        {
            let t = p.tracks.remove(from);
            p.tracks.insert(to.min(p.tracks.len()), t);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_carry_the_revision_and_ops() {
        let body = changes(
            Some(vec![1, 2]),
            vec![append(vec!["spotify:track:x".into()])],
        );
        let bytes = body.write_to_bytes().unwrap();
        let back = ListChanges::parse_from_bytes(&bytes).unwrap();
        assert_eq!(back.base_revision.as_deref(), Some(&[1u8, 2][..]));
        assert_eq!(
            back.deltas[0].ops[0].add.items[0].uri.as_deref(),
            Some("spotify:track:x")
        );
    }

    #[test]
    fn covers_become_square_jpegs() {
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(900, 500)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let jpeg = cover_jpeg(&png).unwrap();
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (500, 500));
    }
}
