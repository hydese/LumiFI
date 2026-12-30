//! The app's windows: the library (where LumiFi opens, settings included) and the mini player as
//! an alternative to it (⌘L / Ctrl+L). They are never open together; the music keeps playing
//! because it lives in `Playback`, not in a window.

use std::path::PathBuf;

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Global, Pixels, Point, Size, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point, px,
    size,
};

use crate::library_window::LibraryWindow;
use crate::mini_player::{self, MiniPlayer};
use crate::settings::settings;
use crate::settings_page::Section;

#[derive(Default)]
struct Windows {
    mini: Option<WindowHandle<MiniPlayer>>,
    library: Option<WindowHandle<LibraryWindow>>,
    /// Where each window was last, so switching back puts it in the same place.
    mini_origin: Option<Point<Pixels>>,
    /// Maximized or not, with the size it goes back to.
    library_bounds: Option<WindowBounds>,
    equalizer: Option<WindowHandle<crate::eq_panel::EqWindow>>,
    /// The queue docked to the strip.
    strip_queue: Option<WindowHandle<crate::strip_queue::StripQueue>>,
    editor: Option<WindowHandle<crate::skin_editor::SkinEditor>>,
    /// The library was opened from the mini player just to show the settings: closing it goes
    /// back to the mini player instead of quitting LumiFi.
    back_to_mini: bool,
}

impl Global for Windows {}

fn windows(cx: &mut App) -> &mut Windows {
    if !cx.has_global::<Windows>() {
        cx.set_global(Windows::default());
    }
    cx.global_mut::<Windows>()
}

/// The screen a point is on. Every window opens with it: gpui on Windows otherwise checks the
/// bounds against the primary screen only and, for a window on another screen, throws them
/// away and opens a big default window on the primary screen.
pub fn display_at(at: Point<Pixels>, cx: &App) -> Option<gpui::DisplayId> {
    cx.displays()
        .into_iter()
        .find(|d| d.bounds().contains(&at))
        .map(|d| d.id())
}

/// Bounds of `size` centered on the screen of the window in front (the library or the mini
/// player), not always on the primary screen.
fn centered_here(window_size: Size<Pixels>, cx: &mut App) -> Bounds<Pixels> {
    let front = cx
        .active_window()
        .or_else(|| windows(cx).library.map(|h| h.into()))
        .or_else(|| windows(cx).mini.map(|h| h.into()))
        .and_then(|w| w.update(cx, |_, window, _| window.bounds().center()).ok());
    let display = front.and_then(|at| display_at(at, cx));
    Bounds::centered(display, window_size, cx)
}

pub fn open_mini(cx: &mut App) {
    let value = settings(cx).read(cx).value.clone();
    let window_size = mini_player::player_size(&value, cx);
    let bounds = match windows(cx).mini_origin {
        Some(origin) => Bounds::new(origin, window_size),
        None => centered_here(window_size, cx),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: display_at(bounds.center(), cx),
        titlebar: Some(TitlebarOptions {
            title: Some(crate::i18n::t("LumiFi").into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(-100.), px(-100.))),
        }),
        kind: WindowKind::Normal,
        // Sizes come from the right-click menu: a fixed window cannot be snapped or stretched.
        is_resizable: false,
        is_minimizable: true,
        // Transparent everywhere: the strip draws its pill with smooth round ends, which a
        // cut-out window shape on Windows cannot do.
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(gpui::WindowDecorations::Client),
        app_id: Some("lumifi".into()),
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| {
        crate::platform::opened(window, cx);
        cx.new(|cx| MiniPlayer::new(window, cx))
    }) {
        Ok(handle) => windows(cx).mini = Some(handle),
        Err(error) => log::error!("cannot open the mini player: {error}"),
    }
}

fn normal_window(title: &str, bounds: WindowBounds, min: Size<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        window_background: WindowBackgroundAppearance::Opaque,
        titlebar: Some(TitlebarOptions {
            title: Some(title.to_owned().into()),
            // No system title bar: the header is the title bar (as in LumiPDF). On macOS the three
            // window buttons sit inside it.
            appears_transparent: true,
            traffic_light_position: Some(point(px(18.), px(19.))),
        }),
        kind: WindowKind::Normal,
        is_resizable: true,
        is_minimizable: true,
        window_min_size: Some(min),
        window_decorations: Some(gpui::WindowDecorations::Client),
        app_id: Some("lumifi".into()),
        ..Default::default()
    }
}

pub fn open_library(cx: &mut App) {
    let saved = windows(cx).library_bounds;
    let bounds = saved.unwrap_or_else(|| {
        let centered = centered_here(size(px(1180.), px(760.)), cx);
        if settings(cx).read(cx).value.library_maximized {
            WindowBounds::Maximized(centered)
        } else {
            WindowBounds::Windowed(centered)
        }
    });
    let mut options = normal_window(crate::i18n::t("LumiFi"), bounds, size(px(720.), px(480.)));
    options.display_id = display_at(bounds.get_bounds().center(), cx);
    match cx.open_window(options, |window, cx| {
        // The system's close (the red light on the Mac, Alt+F4) follows the same rule as the
        // library's own ×.
        window.on_window_should_close(cx, |window, cx| !close_library(window, cx));
        crate::platform::opened(window, cx);
        cx.new(|cx| LibraryWindow::new(window, cx))
    }) {
        Ok(handle) => windows(cx).library = Some(handle),
        Err(error) => log::error!("cannot open the library: {error}"),
    }
}

/// Shows the settings page of the library, opening the library first if the mini player is
/// showing.
pub fn open_settings(section: Option<Section>, cx: &mut App) {
    if windows(cx).library.is_none() {
        let from_mini = windows(cx).mini.is_some();
        toggle_library(cx);
        windows(cx).back_to_mini = from_mini;
    }
    if let Some(handle) = windows(cx).library {
        let _ = handle.update(cx, |view, window, cx| {
            view.show_settings(section, cx);
            window.activate_window();
        });
    }
}

/// Shows the jam: the library, with the queue open on it.
pub fn show_jam(cx: &mut App) {
    if windows(cx).library.is_none() {
        toggle_library(cx);
    }
    if let Some(handle) = windows(cx).library {
        let _ = handle.update(cx, |view, window, cx| {
            view.show_jam(cx);
            window.activate_window();
        });
    }
}

/// LumiFi was opened again: the window showing (library or mini player) comes forward.
pub fn bring_forward(cx: &mut App) {
    let w = windows(cx);
    let target: Option<AnyWindowHandle> =
        w.library.map(Into::into).or_else(|| w.mini.map(Into::into));
    match target {
        Some(handle) => {
            let _ = handle.update(cx, |_, window, _| crate::platform::bring_forward(window));
        }
        None => open_library(cx),
    }
}

/// Puts the keyboard in the library's search field.
pub fn focus_search(cx: &mut App) {
    if let Some(handle) = windows(cx).library {
        let _ = handle.update(cx, |view, window, cx| view.focus_search(window, cx));
    }
}

/// True while the library or the mini player is open. The settings alone do not keep LumiFi
/// running.
pub fn player_is_open(cx: &mut App) -> bool {
    let w = windows(cx);
    let handles: Vec<AnyWindowHandle> = [w.mini.map(Into::into), w.library.map(Into::into)]
        .into_iter()
        .flatten()
        .collect();
    let open = cx.windows();
    handles.iter().any(|h| open.contains(h))
}

/// The library's × (or the system's close). When the library was opened from the mini player
/// only for the settings, it goes back to the mini player and returns true; otherwise it
/// remembers the window's state and returns false, and the window closes (quitting LumiFi).
pub fn close_library(window: &mut gpui::Window, cx: &mut App) -> bool {
    if windows(cx).back_to_mini {
        cx.defer(toggle_library);
        return true;
    }
    remember_maximized(&window.window_bounds(), cx);
    false
}

/// Mini player ⇄ library. The new window opens before the old one closes, so LumiFi never has
/// no player window (which would quit it).
pub fn toggle_library(cx: &mut App) {
    let began = std::time::Instant::now();
    switch_windows(cx);
    // Long enough to be seen: worth knowing when someone says it lags.
    if began.elapsed().as_millis() > 150 {
        log::info!("library ⇄ mini player took {:?}", began.elapsed());
    }
}

fn switch_windows(cx: &mut App) {
    windows(cx).back_to_mini = false;
    let library = windows(cx).library.take();
    if let Some(handle) = library
        && let Ok(bounds) = handle.update(cx, |_, window, _| window.window_bounds())
    {
        windows(cx).library_bounds = Some(bounds);
        remember_maximized(&bounds, cx);
        open_mini(cx);
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        return;
    }
    let mini = windows(cx).mini.take();
    if let Some(handle) = mini
        && let Ok(origin) = handle.update(cx, |_, window, _| window.bounds().origin)
    {
        windows(cx).mini_origin = Some(origin);
        open_library(cx);
        // Only now, with the library open: closing the docked queue while no player window
        // existed made LumiFi think it had been closed, and it quit.
        sync_strip_queue(None, 1.0, false, cx);
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        return;
    }
    sync_strip_queue(None, 1.0, false, cx);
    open_library(cx);
}

/// Remembers for the next launch whether the library was maximized.
pub fn remember_maximized(bounds: &WindowBounds, cx: &mut App) {
    let maximized = matches!(bounds, WindowBounds::Maximized(_));
    let settings = settings(cx);
    if settings.read(cx).value.library_maximized != maximized {
        settings.update(cx, |s, cx| {
            s.update(cx, |v| v.library_maximized = maximized)
        });
    }
}

/// Where the strip's queue goes for a strip at `strip`: under it, or above it when the strip
/// is docked at the bottom of the screen.
fn strip_queue_bounds(strip: Bounds<Pixels>, scale: f32, above: bool) -> Bounds<Pixels> {
    use crate::strip_queue::{GAP, HEIGHT};
    let size = size(strip.size.width, px((HEIGHT * scale).round()));
    let gap = px((GAP * scale).round());
    let y = if above {
        strip.origin.y - size.height - gap
    } else {
        strip.origin.y + strip.size.height + gap
    };
    Bounds::new(point(strip.origin.x, y), size)
}

/// The strip follows its docked queue when the queue is dragged: it goes back to where the
/// queue says it is (just above it, or under it when the queue opens above the strip).
pub fn strip_follows_queue(queue: Bounds<Pixels>, cx: &mut App) {
    // The Mac keeps them together by itself.
    if cfg!(target_os = "macos") {
        return;
    }
    let Some(mini) = windows(cx).mini else {
        return;
    };
    let value = settings(cx).read(cx).value.clone();
    let above = value.mini_dock == crate::settings::Dock::Bottom;
    let gap = px((crate::strip_queue::GAP * value.mini_scale).round());
    let _ = mini.update(cx, |_, window, _| {
        let strip = crate::platform::frame(window);
        let y = if above {
            queue.origin.y + queue.size.height + gap
        } else {
            queue.origin.y - gap - strip.size.height
        };
        let target = Bounds::new(point(queue.origin.x, y), strip.size);
        let off = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() > 0.5;
        if off(strip.origin.x, target.origin.x) || off(strip.origin.y, target.origin.y) {
            crate::platform::set_frame(window, target);
        }
    });
}

/// Shows, moves or hides the queue docked to the strip. `strip` is the strip's place, or None
/// when the strip is gone or the queue is switched off.
pub fn sync_strip_queue(strip: Option<Bounds<Pixels>>, scale: f32, above: bool, cx: &mut App) {
    let existing = windows(cx).strip_queue;
    let open = existing.filter(|h| cx.windows().iter().any(|w| w.window_id() == h.window_id()));
    match (strip, open) {
        (None, Some(handle)) => {
            windows(cx).strip_queue = None;
            let _ = handle.update(cx, |_, window, _| {
                crate::platform::detach(window);
                window.remove_window()
            });
        }
        (None, None) => windows(cx).strip_queue = None,
        (Some(strip), Some(handle)) => {
            let bounds = strip_queue_bounds(strip, scale, above);
            let gap = px((crate::strip_queue::GAP * scale).round());
            let _ = handle.update(cx, |_, window, cx| {
                if crate::platform::place_attached(window, bounds.size.height, gap, above, cx) {
                    return;
                }
                // Exactly under (or over) what the user sees of the strip, same width, set in
                // the system's own pixels: gpui's sizes left it a few pixels narrower and off
                // to one side on Windows.
                let current = crate::platform::frame(window);
                let off = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() > 0.5;
                if off(current.origin.x, bounds.origin.x)
                    || off(current.origin.y, bounds.origin.y)
                    || off(current.size.width, bounds.size.width)
                    || off(current.size.height, bounds.size.height)
                {
                    crate::platform::set_frame(window, bounds);
                }
            });
        }
        (Some(strip), None) => {
            let bounds = strip_queue_bounds(strip, scale, above);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                display_id: display_at(bounds.center(), cx),
                titlebar: None,
                kind: WindowKind::PopUp,
                focus: false,
                show: true,
                is_resizable: false,
                is_minimizable: false,
                // The queue draws its own rounded card, like the strip's pill.
                window_background: WindowBackgroundAppearance::Transparent,
                window_decorations: Some(gpui::WindowDecorations::Client),
                app_id: Some("lumifi".into()),
                ..Default::default()
            };
            match cx.open_window(options, |window, cx| {
                crate::platform::opened(window, cx);
                cx.new(|cx| crate::strip_queue::StripQueue::new(window, cx))
            }) {
                Ok(handle) => {
                    windows(cx).strip_queue = Some(handle);
                    // Owned by the strip: clicking either brings both forward, so on two
                    // screens or under another window they never come apart.
                    let owner = windows(cx)
                        .mini
                        .and_then(|mini| {
                            mini.update(cx, |_, w, _| crate::platform::raw_handle(w))
                                .ok()
                        })
                        .flatten();
                    if let Some(owner) = owner {
                        let _ =
                            handle.update(cx, |_, w, cx| crate::platform::set_owner(w, owner, cx));
                    }
                    // Checked again once it is on screen: where the system really put it is
                    // corrected to the pixel.
                    cx.defer(move |cx| sync_strip_queue(Some(strip), scale, above, cx));
                }
                Err(error) => log::error!("cannot open the strip's queue: {error}"),
            }
        }
    }
}

/// Opens the skin editor on the skin in `folder` (or brings it forward, switching skin).
pub fn open_skin_editor(folder: PathBuf, cx: &mut App) {
    if let Some(handle) = windows(cx).editor
        && handle
            .update(cx, |editor, window, cx| {
                editor.open(folder.clone(), cx);
                window.activate_window();
            })
            .is_ok()
    {
        return;
    }
    let bounds = centered_here(size(px(1240.), px(800.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: display_at(bounds.center(), cx),
        titlebar: Some(TitlebarOptions {
            title: Some(crate::i18n::t("Editor skin · LumiFi").into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(13.))),
        }),
        window_decorations: Some(gpui::WindowDecorations::Client),
        kind: WindowKind::Normal,
        is_resizable: true,
        is_minimizable: true,
        window_min_size: Some(size(px(980.), px(600.))),
        window_background: WindowBackgroundAppearance::Opaque,
        app_id: Some("lumifi".into()),
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| {
        crate::platform::opened(window, cx);
        cx.new(|cx| crate::skin_editor::SkinEditor::new(folder, window, cx))
    }) {
        Ok(handle) => windows(cx).editor = Some(handle),
        Err(error) => log::error!("cannot open the skin editor: {error}"),
    }
}

/// Opens the equalizer in its own window, or brings it forward.
pub fn open_equalizer(cx: &mut App) {
    if let Some(handle) = windows(cx).equalizer
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    open_equalizer_window(cx);
}

/// The EQ button of the player bar: opens the equalizer, or closes it if it is open.
pub fn toggle_equalizer(cx: &mut App) {
    if let Some(handle) = windows(cx).equalizer.take()
        && handle
            .update(cx, |_, window, _| window.remove_window())
            .is_ok()
    {
        return;
    }
    open_equalizer_window(cx);
}

/// The equalizer window is open.
pub fn equalizer_is_open(cx: &App) -> bool {
    cx.try_global::<Windows>()
        .and_then(|w| w.equalizer)
        .is_some_and(|h| cx.windows().iter().any(|w| w.window_id() == h.window_id()))
}

/// The equalizer window's height: its bar plus the whole panel.
const EQ_HEIGHT: f32 = 772.0;

fn open_equalizer_window(cx: &mut App) {
    // Exactly as tall as the equalizer, in both views: nothing to scroll.
    let bounds = centered_here(size(px(800.), px(EQ_HEIGHT)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: display_at(bounds.center(), cx),
        titlebar: Some(TitlebarOptions {
            title: Some(crate::i18n::t("Equalizzatore · LumiFi").into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(13.))),
        }),
        window_decorations: Some(gpui::WindowDecorations::Client),
        kind: WindowKind::Normal,
        is_resizable: true,
        is_minimizable: true,
        window_min_size: Some(size(px(800.), px(EQ_HEIGHT))),
        window_background: WindowBackgroundAppearance::Opaque,
        app_id: Some("lumifi".into()),
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| {
        crate::platform::opened(window, cx);
        cx.new(|cx| crate::eq_panel::EqWindow::new(window, cx))
    }) {
        Ok(handle) => windows(cx).equalizer = Some(handle),
        Err(error) => log::error!("cannot open the equalizer: {error}"),
    }
}
