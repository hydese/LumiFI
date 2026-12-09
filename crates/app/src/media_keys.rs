//! macOS: the media keys (F7 previous, F8 play/pause, F9 next), the AirPods and the "Now Playing"
//! box in Control Centre. macOS sends them to the app that says what is playing, through
//! MPRemoteCommandCenter; LumiFi tells MPNowPlayingInfoCenter about the track and listens.
//! Elsewhere nothing happens.

use gpui::App;

#[cfg(target_os = "macos")]
use crate::playback::playback;

/// What a media key asks for.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Key {
    Toggle,
    Play,
    Pause,
    Next,
    Previous,
    /// Seconds from the start, from the bar in Control Centre.
    Seek(f64),
}

/// Starts listening to the media keys and keeps "Now Playing" in step with the music.
pub fn install(cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        let Some(keys) = mac::install() else {
            return;
        };
        let audio = playback(cx);
        cx.spawn({
            let audio = audio.clone();
            async move |cx| {
                let mut keys = keys;
                while let Some(key) = keys.recv().await {
                    let _ = audio.update(cx, |p, cx| match key {
                        Key::Toggle => p.toggle_play(cx),
                        Key::Play if p.shown_paused() => p.toggle_play(cx),
                        Key::Pause if !p.shown_paused() => p.toggle_play(cx),
                        Key::Play | Key::Pause => {}
                        Key::Next => p.next(cx),
                        Key::Previous => p.previous(cx),
                        Key::Seek(at) => {
                            p.seek_to(std::time::Duration::from_secs_f64(at.max(0.0)), cx);
                        }
                    });
                }
            }
        })
        .detach();
        // What macOS was last told: the track, paused, the position and when.
        let mut told: Option<(Option<mac::Track>, bool, f64, std::time::Instant)> = None;
        cx.observe(&audio, move |audio, cx| {
            let p = audio.read(cx);
            let now = p.shown_now().map(|n| mac::Track {
                title: n.title.to_string(),
                artist: n.artist.as_ref().map(|a| a.to_string()),
                album: n.album.as_ref().map(|a| a.to_string()),
                duration: n.duration.map(|d| d.as_secs_f64()),
            });
            let paused = p.shown_paused();
            let at = p.shown_position().as_secs_f64();
            // Tell macOS only when something it shows changed, or the position jumped.
            let same = told.as_ref().is_some_and(|(t, was, from, since)| {
                let expected = if *was {
                    *from
                } else {
                    from + since.elapsed().as_secs_f64()
                };
                *t == now && *was == paused && (at - expected).abs() < 2.0
            });
            if !same {
                mac::tell(now.as_ref(), paused, at);
                told = Some((now, paused, at, std::time::Instant::now()));
            }
        })
        .detach();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
}

#[cfg(target_os = "macos")]
// Talks to MediaPlayer.framework through the Objective-C runtime.
#[allow(unsafe_code)]
mod mac {
    use std::ffi::CString;
    use std::sync::OnceLock;

    use objc::declare::ClassDecl;
    use objc::runtime::{Class, Object, Sel, YES};
    use objc::{class, msg_send, sel, sel_impl};
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

    use super::Key;

    #[link(name = "MediaPlayer", kind = "framework")]
    unsafe extern "C" {
        static MPMediaItemPropertyTitle: *mut Object;
        static MPMediaItemPropertyArtist: *mut Object;
        static MPMediaItemPropertyAlbumTitle: *mut Object;
        static MPMediaItemPropertyPlaybackDuration: *mut Object;
        static MPNowPlayingInfoPropertyElapsedPlaybackTime: *mut Object;
        static MPNowPlayingInfoPropertyPlaybackRate: *mut Object;
    }

    /// MPRemoteCommandHandlerStatusSuccess.
    const SUCCESS: isize = 0;
    /// MPNowPlayingPlaybackState: playing, paused, stopped.
    const PLAYING: usize = 1;
    const PAUSED: usize = 2;
    const STOPPED: usize = 3;

    static SENDER: OnceLock<UnboundedSender<Key>> = OnceLock::new();

    #[derive(Debug, Clone, PartialEq)]
    pub struct Track {
        pub title: String,
        pub artist: Option<String>,
        pub album: Option<String>,
        pub duration: Option<f64>,
    }

    fn send(key: Key) -> isize {
        if let Some(sender) = SENDER.get() {
            let _ = sender.send(key);
        }
        SUCCESS
    }

    extern "C" fn toggle(_: &Object, _: Sel, _: *mut Object) -> isize {
        send(Key::Toggle)
    }
    extern "C" fn play(_: &Object, _: Sel, _: *mut Object) -> isize {
        send(Key::Play)
    }
    extern "C" fn pause(_: &Object, _: Sel, _: *mut Object) -> isize {
        send(Key::Pause)
    }
    extern "C" fn next(_: &Object, _: Sel, _: *mut Object) -> isize {
        send(Key::Next)
    }
    extern "C" fn previous(_: &Object, _: Sel, _: *mut Object) -> isize {
        send(Key::Previous)
    }
    extern "C" fn seek(_: &Object, _: Sel, event: *mut Object) -> isize {
        if event.is_null() {
            return SUCCESS;
        }
        // SAFETY: macOS hands an MPChangePlaybackPositionCommandEvent to this command.
        let at: f64 = unsafe { msg_send![event, positionTime] };
        send(Key::Seek(at))
    }

    /// The Objective-C class whose object receives the commands.
    fn listener_class() -> Option<&'static Class> {
        let mut decl = ClassDecl::new("LumiFiMediaKeys", class!(NSObject))?;
        type Handler = extern "C" fn(&Object, Sel, *mut Object) -> isize;
        // SAFETY: each method has the signature MPRemoteCommand's target/action expects.
        unsafe {
            decl.add_method(sel!(lumiToggle:), toggle as Handler);
            decl.add_method(sel!(lumiPlay:), play as Handler);
            decl.add_method(sel!(lumiPause:), pause as Handler);
            decl.add_method(sel!(lumiNext:), next as Handler);
            decl.add_method(sel!(lumiPrevious:), previous as Handler);
            decl.add_method(sel!(lumiSeek:), seek as Handler);
        }
        Some(decl.register())
    }

    pub fn install() -> Option<UnboundedReceiver<Key>> {
        if SENDER.get().is_some() || Class::get("MPRemoteCommandCenter").is_none() {
            return None;
        }
        let class = listener_class()?;
        let (sender, receiver) = unbounded_channel();
        SENDER.set(sender).ok()?;
        // SAFETY: plain AppKit/MediaPlayer calls on the main thread; the listener lives for the
        // whole run (never released), as the command center keeps only a weak reference.
        unsafe {
            let listener: *mut Object = msg_send![class, new];
            let center: *mut Object = msg_send![class!(MPRemoteCommandCenter), sharedCommandCenter];
            let pairs: [(Sel, Sel); 6] = [
                (sel!(togglePlayPauseCommand), sel!(lumiToggle:)),
                (sel!(playCommand), sel!(lumiPlay:)),
                (sel!(pauseCommand), sel!(lumiPause:)),
                (sel!(nextTrackCommand), sel!(lumiNext:)),
                (sel!(previousTrackCommand), sel!(lumiPrevious:)),
                (sel!(changePlaybackPositionCommand), sel!(lumiSeek:)),
            ];
            for (getter, action) in pairs {
                let command: *mut Object = objc::Message::send_message(&*center, getter, ())
                    .unwrap_or(std::ptr::null_mut());
                if command.is_null() {
                    continue;
                }
                let _: () = msg_send![command, setEnabled: YES];
                let _: *mut Object = msg_send![command, addTarget: listener action: action];
            }
        }
        Some(receiver)
    }

    /// An autoreleased NSString.
    unsafe fn string(text: &str) -> *mut Object {
        let text = CString::new(text.replace('\0', "")).unwrap_or_default();
        // SAFETY: a valid C string.
        unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
    }

    unsafe fn number(value: f64) -> *mut Object {
        // SAFETY: plain Foundation call.
        unsafe { msg_send![class!(NSNumber), numberWithDouble: value] }
    }

    /// Shows `now` in "Now Playing"; nothing when it's `None`.
    pub fn tell(now: Option<&Track>, paused: bool, at: f64) {
        // SAFETY: Foundation and MediaPlayer calls on the main thread, inside their own
        // autorelease pool; the keys are MediaPlayer's own constants.
        unsafe {
            let pool: *mut Object = msg_send![class!(NSAutoreleasePool), new];
            let center: *mut Object = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
            match now {
                None => {
                    let _: () =
                        msg_send![center, setNowPlayingInfo: std::ptr::null_mut::<Object>()];
                    let _: () = msg_send![center, setPlaybackState: STOPPED];
                }
                Some(track) => {
                    let info: *mut Object = msg_send![class!(NSMutableDictionary), dictionary];
                    let put = |value: *mut Object, key: *mut Object| {
                        let _: () = msg_send![info, setObject: value forKey: key];
                    };
                    put(string(&track.title), MPMediaItemPropertyTitle);
                    if let Some(artist) = &track.artist {
                        put(string(artist), MPMediaItemPropertyArtist);
                    }
                    if let Some(album) = &track.album {
                        put(string(album), MPMediaItemPropertyAlbumTitle);
                    }
                    if let Some(duration) = track.duration {
                        put(number(duration), MPMediaItemPropertyPlaybackDuration);
                    }
                    put(number(at), MPNowPlayingInfoPropertyElapsedPlaybackTime);
                    put(
                        number(if paused { 0.0 } else { 1.0 }),
                        MPNowPlayingInfoPropertyPlaybackRate,
                    );
                    let _: () = msg_send![center, setNowPlayingInfo: info];
                    let state = if paused { PAUSED } else { PLAYING };
                    let _: () = msg_send![center, setPlaybackState: state];
                }
            }
            let _: () = msg_send![pool, drain];
        }
    }
}
