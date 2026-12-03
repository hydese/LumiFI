//! The messages LumiFi and the Jam server exchange (see `server/jam/src/index.ts`).

use serde::{Deserialize, Serialize};

/// A track as every LumiFi can find it in its own service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub title: String,
    pub artists: Vec<String>,
    /// Milliseconds.
    pub duration: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    /// The Spotify track id, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spotify: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Item {
    pub item: String,
    pub track: Track,
    /// The member who added it.
    pub by: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub service: String,
    pub joined: i64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Playing {
    pub item: String,
    pub track: Track,
    pub by: String,
    /// Position (ms) at `since` (server time); while playing, position = at + (now - since).
    pub at: i64,
    pub since: i64,
    pub paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Permissions {
    pub can_skip: bool,
    pub can_pause: bool,
    pub can_remove: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct State {
    pub code: String,
    pub host: Option<String>,
    pub members: Vec<Member>,
    pub queue: Vec<Item>,
    pub playing: Option<Playing>,
    /// What has played, oldest first.
    pub played: Vec<Track>,
    pub settings: Permissions,
}

impl State {
    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }
}

/// From LumiFi to the server.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Send {
    Hello { name: String, service: String },
    Ping { t0: i64 },
    Add { track: Track },
    Remove { item: String },
    Skip,
    Pause,
    Resume,
    Seek { position: i64 },
    Ended { item: String },
    Settings(Permissions),
    Leave,
}

/// From the server to LumiFi.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Receive {
    Welcome { you: String, state: State },
    State { state: State },
    Pong { t0: i64, server: i64 },
    Error { code: String, message: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_match_the_server() {
        let hello = serde_json::to_string(&Send::Hello {
            name: "Leo".into(),
            service: "spotify".into(),
        })
        .unwrap();
        assert_eq!(
            hello,
            r#"{"type":"hello","name":"Leo","service":"spotify"}"#
        );
        assert_eq!(
            serde_json::to_string(&Send::Skip).unwrap(),
            r#"{"type":"skip"}"#
        );
        let settings = serde_json::to_string(&Send::Settings(Permissions {
            can_skip: true,
            can_pause: false,
            can_remove: false,
        }))
        .unwrap();
        assert_eq!(
            settings,
            r#"{"type":"settings","can_skip":true,"can_pause":false,"can_remove":false}"#
        );

        let raw = r#"{"type":"welcome","you":"a1","state":{"code":"XDKDZ8","host":"a1",
            "members":[{"id":"a1","name":"Leo","service":"spotify","joined":1}],
            "queue":[],"playing":{"item":"i1","track":{"title":"Hotel California",
            "artists":["Eagles"],"duration":391000,"spotify":"40riOy7x9W7GXjyGp4pjAv"},
            "by":"a1","at":0,"since":1000,"paused":false},"played":[],
            "settings":{"can_skip":true,"can_pause":false,"can_remove":false}}}"#;
        let Receive::Welcome { you, state } = serde_json::from_str(raw).unwrap() else {
            panic!("welcome expected");
        };
        assert_eq!(you, "a1");
        assert_eq!(state.member("a1").unwrap().name, "Leo");
        let playing = state.playing.unwrap();
        assert_eq!(
            playing.track.spotify.as_deref(),
            Some("40riOy7x9W7GXjyGp4pjAv")
        );
        assert_eq!(playing.track.isrc, None);

        let pong: Receive = serde_json::from_str(r#"{"type":"pong","t0":5,"server":9}"#).unwrap();
        assert!(matches!(pong, Receive::Pong { t0: 5, server: 9 }));
    }
}
