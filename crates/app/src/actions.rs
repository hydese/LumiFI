//! Everything LumiFi can be told to do, from buttons, keys or the menu bar. Playback actions are
//! handled once for the whole app, so they work the same in the mini player and the library.

use gpui::{App, KeyBinding, PathPromptOptions, actions};

use crate::playback::playback;
use crate::settings::settings;

actions!(
    lumifi,
    [
        TogglePlay,
        Next,
        Previous,
        ToggleShuffle,
        CycleRepeat,
        ToggleMute,
        VolumeUp,
        VolumeDown,
        SeekForward,
        SeekBack,
        Open,
        ToggleOnTop,
        ToggleLibrary,
        ToggleQueue,
        OpenSettings,
        FocusSearch,
        SelectAll,
        ClearSelection,
        Quit,
        ZoomIn,
        ZoomOut,
        ZoomReset,
    ]
);

/// The key context both windows set on their root.
pub const PLAYER_CONTEXT: &str = "Player";

pub fn bind_keys(cx: &mut App) {
    // Not while typing in a text field: there, space and letters are text.
    let ctx = Some("Player && !TextInput");
    cx.bind_keys([
        KeyBinding::new("space", TogglePlay, ctx),
        KeyBinding::new("right", Next, ctx),
        KeyBinding::new("left", Previous, ctx),
        KeyBinding::new("shift-right", SeekForward, ctx),
        KeyBinding::new("shift-left", SeekBack, ctx),
        KeyBinding::new("up", VolumeUp, ctx),
        KeyBinding::new("down", VolumeDown, ctx),
        KeyBinding::new("m", ToggleMute, ctx),
        KeyBinding::new("s", ToggleShuffle, ctx),
        KeyBinding::new("r", CycleRepeat, ctx),
        KeyBinding::new("t", ToggleOnTop, ctx),
        KeyBinding::new("q", ToggleQueue, ctx),
        KeyBinding::new("secondary-a", SelectAll, ctx),
        KeyBinding::new("escape", ClearSelection, ctx),
        KeyBinding::new("secondary-,", OpenSettings, None),
        KeyBinding::new("secondary-f", FocusSearch, None),
        KeyBinding::new("secondary-l", ToggleLibrary, None),
        KeyBinding::new("secondary-o", Open, None),
        KeyBinding::new("secondary-q", Quit, None),
        KeyBinding::new("secondary-=", ZoomIn, None),
        KeyBinding::new("secondary-+", ZoomIn, None),
        KeyBinding::new("secondary-shift-=", ZoomIn, None),
        KeyBinding::new("secondary--", ZoomOut, None),
        KeyBinding::new("secondary-0", ZoomReset, None),
    ]);
}

/// Playback and settings actions that do not depend on a window.
pub fn register_global(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| quit(cx));
    cx.on_action(|_: &ZoomIn, cx| zoom_by(1, cx));
    cx.on_action(|_: &ZoomOut, cx| zoom_by(-1, cx));
    cx.on_action(|_: &ZoomReset, cx| zoom_by(0, cx));
    cx.on_action(|_: &ToggleOnTop, cx| {
        settings(cx).update(cx, |s, cx| {
            s.update(cx, |v| v.always_on_top = !v.always_on_top)
        });
    });
    // The mini player's docked queue; the library handles it itself (its own queue panel).
    cx.on_action(|_: &ToggleQueue, cx| {
        settings(cx).update(cx, |s, cx| s.update(cx, |v| v.strip_queue = !v.strip_queue));
    });
    cx.on_action(|_: &TogglePlay, cx| playback(cx).update(cx, |p, cx| p.toggle_play(cx)));
    cx.on_action(|_: &Next, cx| playback(cx).update(cx, |p, cx| p.next(cx)));
    cx.on_action(|_: &Previous, cx| playback(cx).update(cx, |p, cx| p.previous(cx)));
    cx.on_action(|_: &ToggleShuffle, cx| playback(cx).update(cx, |p, cx| p.toggle_shuffle(cx)));
    cx.on_action(|_: &CycleRepeat, cx| playback(cx).update(cx, |p, cx| p.cycle_repeat(cx)));
    cx.on_action(|_: &ToggleMute, cx| playback(cx).update(cx, |p, cx| p.toggle_mute(cx)));
    cx.on_action(|_: &SeekForward, cx| playback(cx).update(cx, |p, cx| p.seek_by(10, cx)));
    cx.on_action(|_: &SeekBack, cx| playback(cx).update(cx, |p, cx| p.seek_by(-10, cx)));
    cx.on_action(|_: &VolumeUp, cx| {
        playback(cx).update(cx, |p, cx| p.set_volume(p.shown_volume() + 0.05, cx));
        save_volume(cx);
    });
    cx.on_action(|_: &VolumeDown, cx| {
        playback(cx).update(cx, |p, cx| p.set_volume(p.shown_volume() - 0.05, cx));
        save_volume(cx);
    });
    cx.on_action(|_: &Open, cx| {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Apri".into()),
        });
        cx.spawn(async move |cx| {
            if let Ok(Ok(Some(paths))) = answer.await {
                let _ = cx.update(|cx| playback(cx).update(cx, |p, cx| p.open_paths(paths, cx)));
            }
        })
        .detach();
    });
}

/// The library's zoom steps, as in a browser.
pub const ZOOMS: [f32; 9] = [0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75];

/// One zoom step bigger (1), smaller (-1), or back to normal (0).
pub fn zoom_by(step: i32, cx: &mut App) {
    let now = settings(cx).read(cx).value.zoom;
    let here = ZOOMS
        .iter()
        .position(|z| (z - now).abs() < 0.01)
        .unwrap_or(4) as i32;
    let zoom = if step == 0 {
        1.0
    } else {
        ZOOMS[(here + step).clamp(0, ZOOMS.len() as i32 - 1) as usize]
    };
    settings(cx).update(cx, |s, cx| s.update(cx, |v| v.zoom = zoom));
    crate::zoom::changed(cx);
}

/// Remembers the volume for the next launch.
pub fn save_volume(cx: &mut App) {
    let volume = playback(cx).read(cx).volume();
    settings(cx).update(cx, |s, cx| {
        if (s.value.volume - volume).abs() > f32::EPSILON {
            s.update(cx, |v| v.volume = volume);
        }
    });
}

/// Saves where the music was and closes LumiFi.
pub fn quit(cx: &mut App) {
    playback(cx).update(cx, |p, _| p.save_session());
    crate::updates::before_quit(cx);
    cx.quit();
}
