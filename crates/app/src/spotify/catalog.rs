//! What LumiFi knows about the user's Spotify: tracks, liked songs, playlists, saved albums and
//! followed artists. Readable from any thread (the library rows, the engine's opener) and saved
//! to disk, so the library shows straight away at the next launch.

use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpTrack {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub artist_ids: Vec<String>,
    pub album: String,
    pub album_id: String,
    pub duration_ms: u64,
    /// Cover, about 300 pixels.
    pub image: Option<String>,
    /// Cover, about 640 pixels (for the now-playing views).
    pub image_large: Option<String>,
    pub number: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpPlaylist {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub image: Option<String>,
    pub total: usize,
    /// Changes when the playlist does: the tracks are fetched again only then.
    pub snapshot: String,
    pub tracks: Vec<String>,
    /// `tracks` holds the whole playlist for `snapshot`.
    pub loaded: bool,
    /// The Spotify folder it sits in ("Studio / Lofi" when nested), empty at the top.
    pub folder: String,
    /// The account can change it (its own or collaborative).
    pub editable: bool,
    pub description: String,
    pub public: bool,
    /// When it went into the library (made or followed), in milliseconds since 1970.
    pub added: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpAlbum {
    pub id: String,
    pub name: String,
    pub artists: Vec<String>,
    /// The artists' ids, beside their names (empty when the listing did not give them).
    pub artist_ids: Vec<String>,
    pub image: Option<String>,
    pub year: String,
    pub tracks: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpArtist {
    pub id: String,
    pub name: String,
    pub image: Option<String>,
}

/// An artist's page: popular tracks and albums.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtistPage {
    pub top: Vec<String>,
    pub albums: Vec<String>,
}

/// A Spotify user's public profile, for their page.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserPage {
    pub name: String,
    pub image: Option<String>,
    pub followers: u64,
    /// How many people they follow (`None` when Spotify does not say).
    pub following: Option<u64>,
    /// Their public playlists, as they put them on their profile (kept in `found_playlists`).
    pub playlists: Vec<String>,
    /// Artists they listened to lately, when their profile shows them (kept in `artists`).
    pub recent_artists: Vec<String>,
    /// Spotify does not have this profile.
    pub missing: bool,
    /// The account follows them (`None` when Spotify does not say).
    pub followed: Option<bool>,
}

/// Someone in a list of followers or followed: a user, or an artist.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    /// `spotify:user:…` or `spotify:artist:…`.
    pub uri: String,
    pub name: String,
    pub image: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct User {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub user: Option<User>,
    pub tracks: HashMap<String, SpTrack>,
    /// "Brani che ti piacciono", newest first.
    pub liked: Vec<String>,
    #[serde(skip)]
    pub liked_set: HashSet<String>,
    pub playlists: Vec<SpPlaylist>,
    /// Saved albums, newest first.
    pub saved_albums: Vec<String>,
    /// Followed artists.
    pub followed: Vec<String>,
    /// Every album and artist seen (saved, searched or opened).
    pub albums: HashMap<String, SpAlbum>,
    pub artists: HashMap<String, SpArtist>,
    pub artist_pages: HashMap<String, ArtistPage>,
    /// Playlists met in search, not among the user's.
    pub found_playlists: HashMap<String, SpPlaylist>,
    /// Spotify's Home for the account, as it was last fetched.
    pub home: Vec<HomeShelf>,
    /// When each playlist was last played (ms since 1970), by Spotify's record of recent
    /// listening and by LumiFi's own.
    pub played: HashMap<String, i64>,
    /// Display names of the playlists' owners, by username.
    pub owners: HashMap<String, String>,
    /// Users' public profiles, by username.
    pub user_pages: HashMap<String, UserPage>,
    /// Who follows a user ("name/followers") and whom they follow ("name/following").
    pub people: HashMap<String, Vec<Person>>,
}

/// A row of Spotify's Home: a title and what is in it, as Spotify URIs (`spotify:album:…`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeShelf {
    /// In the interface's language.
    pub title: String,
    /// The title in Italian, which tells the rows apart whatever the language.
    pub key: String,
    pub items: Vec<String>,
    /// The tiles at the top (recently played), not a row.
    pub shortcuts: bool,
}

impl Catalog {
    /// The owner of a playlist as a person reads it: their name, "Spotify", or nothing when all
    /// that is known is an account code.
    pub fn owner_name(&self, username: &str) -> String {
        if username.eq_ignore_ascii_case("spotify") {
            return "Spotify".into();
        }
        if let Some(user) = &self.user
            && user.id == username
            && !user.name.is_empty()
        {
            return user.name.clone();
        }
        if let Some(name) = self.owners.get(username).filter(|n| !n.is_empty()) {
            return name.clone();
        }
        let code = username.len() >= 20 && username.chars().all(|c| c.is_ascii_alphanumeric());
        if code {
            String::new()
        } else {
            username.to_owned()
        }
    }

    /// When the playlist was last played (0: not known).
    pub fn played_at(&self, id: &str) -> i64 {
        self.played.get(id).copied().unwrap_or(0)
    }

    /// The user's playlists, the most recently played first; the others keep Spotify's order.
    pub fn playlists_by_recent(&self) -> Vec<&SpPlaylist> {
        let mut lists: Vec<&SpPlaylist> = self.playlists.iter().collect();
        lists.sort_by_key(|p| std::cmp::Reverse(self.played_at(&p.id)));
        lists
    }

    pub fn playlist(&self, id: &str) -> Option<&SpPlaylist> {
        self.playlists
            .iter()
            .find(|p| p.id == id)
            .or_else(|| self.found_playlists.get(id))
    }

    pub fn playlist_mut(&mut self, id: &str) -> Option<&mut SpPlaylist> {
        match self.playlists.iter().position(|p| p.id == id) {
            Some(i) => Some(&mut self.playlists[i]),
            None => self.found_playlists.get_mut(id),
        }
    }

    pub fn album(&self, id: &str) -> Option<&SpAlbum> {
        self.albums.get(id)
    }

    pub fn artist(&self, id: &str) -> Option<&SpArtist> {
        self.artists.get(id)
    }

    pub fn add_track(&mut self, track: SpTrack) {
        if !track.id.is_empty() {
            self.tracks.insert(track.id.clone(), track);
        }
    }

    /// An album's artists with their ids, for links: from the album, or else from its tracks
    /// (which carry them); `None` when an id is missing.
    pub fn album_artists(&self, album: &SpAlbum) -> Option<Vec<(String, String)>> {
        let ids: Vec<String> = if album.artist_ids.len() == album.artists.len() {
            album.artist_ids.clone()
        } else {
            let mut known: HashMap<&str, &str> = HashMap::new();
            for track in album.tracks.iter().filter_map(|t| self.tracks.get(t)) {
                for (name, id) in track.artists.iter().zip(&track.artist_ids) {
                    known.entry(name.as_str()).or_insert(id.as_str());
                }
            }
            album
                .artists
                .iter()
                .map(|name| known.get(name.as_str()).map(|id| id.to_string()))
                .collect::<Option<Vec<_>>>()?
        };
        (!ids.is_empty() && ids.iter().all(|id| !id.is_empty()))
            .then(|| album.artists.iter().cloned().zip(ids).collect())
    }

    pub fn add_album(&mut self, album: SpAlbum) {
        if album.id.is_empty() {
            return;
        }
        // Keep the tracks already fetched when a listing brings the album without them.
        let old = self.albums.get(&album.id);
        let tracks = match old {
            Some(old) if album.tracks.is_empty() => old.tracks.clone(),
            _ => album.tracks.clone(),
        };
        let artist_ids = match old {
            Some(old) if album.artist_ids.is_empty() => old.artist_ids.clone(),
            _ => album.artist_ids.clone(),
        };
        self.albums.insert(
            album.id.clone(),
            SpAlbum {
                tracks,
                artist_ids,
                ..album
            },
        );
    }

    pub fn add_artist(&mut self, artist: SpArtist) {
        if artist.id.is_empty() {
            return;
        }
        // A listing without a picture doesn't take away the one known.
        let image = artist
            .image
            .clone()
            .or_else(|| self.artists.get(&artist.id).and_then(|a| a.image.clone()));
        self.artists
            .insert(artist.id.clone(), SpArtist { image, ..artist });
    }

    fn rebuild(&mut self) {
        self.liked_set = self.liked.iter().cloned().collect();
    }

    /// Paths of liked songs, for the shuffle top-up and the queue.
    pub fn liked_paths(&self) -> Vec<PathBuf> {
        self.liked.iter().map(|id| super::track_path(id)).collect()
    }
}

/// The catalog's lock. Unlike the standard one, a thread already reading may read again while
/// another waits to write: a window that draws a name inside a list would otherwise freeze when
/// new tracks arrive at that moment.
#[derive(Default)]
pub struct Lock(parking_lot::RwLock<Catalog>);

impl Lock {
    /// Never fails: a `Result` so that it reads like the standard lock.
    pub fn read(&self) -> Result<parking_lot::RwLockReadGuard<'_, Catalog>, Infallible> {
        Ok(self.0.read_recursive())
    }

    fn write(&self) -> parking_lot::RwLockWriteGuard<'_, Catalog> {
        self.0.write()
    }
}

static CATALOG: LazyLock<Lock> = LazyLock::new(Lock::default);

pub fn catalog() -> &'static Lock {
    &CATALOG
}

/// Changes the catalog, then saves it and lets the windows know.
pub fn update(change: impl FnOnce(&mut Catalog)) {
    {
        let mut catalog = CATALOG.write();
        change(&mut catalog);
        catalog.rebuild();
    }
    save();
    super::changed();
}

pub fn set_liked(id: &str, liked: bool) {
    update(|c| {
        c.liked.retain(|t| t != id);
        if liked {
            c.liked.insert(0, id.to_owned());
        }
    });
}

fn file() -> PathBuf {
    super::core::folder().join("library.json")
}

fn save() {
    let Ok(catalog) = CATALOG.read();
    if catalog.user.is_none() {
        return;
    }
    let _ = std::fs::create_dir_all(super::core::folder());
    match serde_json::to_vec(&*catalog) {
        Ok(bytes) => {
            // Written aside and moved in place, so a crash never leaves half a file.
            let target = file();
            let temp = target.with_extension("json.tmp");
            if std::fs::write(&temp, bytes).is_ok() {
                let _ = std::fs::rename(&temp, &target);
            }
        }
        Err(error) => log::warn!("spotify: cannot save the library: {error}"),
    }
}

pub fn load_from_disk() {
    let Some(loaded) = std::fs::read(file())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Catalog>(&bytes).ok())
    else {
        return;
    };
    {
        let mut catalog = CATALOG.write();
        *catalog = loaded;
        catalog.rebuild();
    }
}

/// Signed out: nothing of that account stays.
pub fn clear() {
    {
        let mut catalog = CATALOG.write();
        *catalog = Catalog::default();
    }
    let _ = std::fs::remove_file(file());
    super::changed();
}

/// A playlist's owner as the search and the Home say it: already the name people read, not the
/// account's (those are lowercase, without spaces).
pub fn is_a_name(owner: &str) -> bool {
    owner
        .chars()
        .any(|c| c.is_uppercase() || c.is_whitespace() || !c.is_ascii())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn albums_keep_their_tracks_when_listed_again() {
        let mut c = Catalog::default();
        c.add_album(SpAlbum {
            id: "a".into(),
            name: "Uno".into(),
            tracks: vec!["t1".into(), "t2".into()],
            ..Default::default()
        });
        c.add_album(SpAlbum {
            id: "a".into(),
            name: "Uno (nuovo nome)".into(),
            ..Default::default()
        });
        let album = c.album("a").unwrap();
        assert_eq!(album.name, "Uno (nuovo nome)");
        assert_eq!(album.tracks.len(), 2);
    }

    #[test]
    fn liked_set_follows_the_list() {
        let mut c = Catalog {
            liked: vec!["x".into(), "y".into()],
            ..Default::default()
        };
        c.rebuild();
        assert!(c.liked_set.contains("y"));
        assert_eq!(c.liked_paths()[0], super::super::track_path("x"));
    }
}
