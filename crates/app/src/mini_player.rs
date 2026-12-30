//! The mini player, in the two shapes of the approved design: a strip (480×72) and a square
//! (280×280). Sizes come from the right-click menu (75–200%), never from dragging the border,
//! so the system cannot snap or stretch it. It only draws: the music lives in [`Playback`].

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, Context, Entity, ExternalPaths, FocusHandle,
    FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement, Pixels, Point, Rems, Render, Rgba, ScrollWheelEvent, SharedString, Size,
    StatefulInteractiveElement, Styled, StyledImage, Task, Window, div, img, point, prelude::*, px,
    rems, size, svg,
};
use lumifi_engine::format_time;

use crate::actions::*;
use crate::mini_menu;
use crate::platform;
use crate::playback::{Playback, playback};
use crate::queue::Repeat;
use crate::settings::{Dock, MiniStyle, Settings, SettingsModel, settings};
use crate::theme::Theme;
use crate::widgets::{SlideEvent, slider};

#[path = "skin_view.rs"]
mod skin_view;

/// Height of the square's extra controls (times, buttons, volume) when they are up.
const SQUARE_EXTRA: f32 = 100.0;

// The strip's layout, in design points (560 × 72): cover, text, the speaker beside the bar it
// turns into the volume, then shuffle, previous, play, next, repeat. It is symmetric: the
// cover's centre is as far from the left end (12 + 48 / 2 = 36) as repeat's centre from the
// right end (21 + 30 / 2). Nothing appears, vanishes or moves: every button stays in its place.
// Under repeat, a small triangle opens and closes the docked queue.
const STRIP_WIDTH: f32 = 560.0;
/// The strip's corners: the same as the library's player bar and the docked queue. Not a full
/// pill, whose ends would leave Apple's curve no straight side to start from.
pub const STRIP_RADIUS: f32 = 24.0;
/// The cover: 12 from top and bottom, and from the left end, so its round corners (12) sit
/// concentric with the strip's corners (24 = 12 + 12).
const STRIP_COVER: f32 = 48.0;
const STRIP_PAD_LEFT: f32 = 12.0;
const STRIP_PAD_RIGHT: f32 = 21.0;
const STRIP_COVER_GAP: f32 = 12.0;
/// Between the text and the first button.
const STRIP_TEXT_GAP: f32 = 14.0;
/// Every round button but play.
const STRIP_BUTTON: f32 = 30.0;
const STRIP_PLAY: f32 = 40.0;
const STRIP_PLAY_MARGIN: f32 = 4.0;
/// Between the speaker and the playing group.
const STRIP_GROUP_GAP: f32 = 10.0;
/// How long the volume stays on the bar after the mouse leaves the speaker and the bar.
const VOLUME_LINGER: Duration = Duration::from_millis(700);
/// The text's room: the strip minus paddings, cover, gaps and the six buttons.
const STRIP_TEXT_ROOM: f32 = STRIP_WIDTH
    - STRIP_PAD_LEFT
    - STRIP_COVER
    - STRIP_COVER_GAP
    - STRIP_TEXT_GAP
    - (5.0 * STRIP_BUTTON + STRIP_PLAY + 2.0 * STRIP_PLAY_MARGIN + STRIP_GROUP_GAP)
    - STRIP_PAD_RIGHT;
/// The cover's glow: how strong behind the cover, and where (0–1 of the width) it is gone.
const STRIP_GLOW_ALPHA: f32 = 0.5;
const STRIP_GLOW_END: f32 = 0.62;

/// Fast start, soft landing: the strip's hover moves use it both ways.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// `base` with `over` laid on it at `alpha`.
pub(crate) fn mix(base: Rgba, over: Rgba, alpha: f32) -> Rgba {
    Rgba {
        r: base.r + (over.r - base.r) * alpha,
        g: base.g + (over.g - base.g) * alpha,
        b: base.b + (over.b - base.b) * alpha,
        a: base.a,
    }
}

/// The strip's cover colour, dissolving from one song's to the next over half a second (as the
/// library's glow does): the colour slides across, and fades in or out when there is none.
#[derive(Default)]
pub(crate) struct StripGlow {
    from: Option<Rgba>,
    to: Option<Rgba>,
    since: Option<std::time::Instant>,
}

impl StripGlow {
    const DISSOLVE: Duration = Duration::from_millis(500);

    /// The colour to draw now and how strongly (0–1), for the colour `wanted`.
    pub(crate) fn at(&mut self, wanted: Option<Rgba>, window: &mut Window) -> Option<(Rgba, f32)> {
        if wanted != self.to {
            // Start from wherever the last dissolve had got to.
            self.from = self.current().map(|(c, k)| Rgba { a: k, ..c });
            self.to = wanted;
            self.since = Some(std::time::Instant::now());
        }
        let shown = self.current();
        if self.since.is_some() {
            window.request_animation_frame();
        }
        shown
    }

    fn current(&mut self) -> Option<(Rgba, f32)> {
        let t = self
            .since
            .map(|since| (since.elapsed().as_secs_f32() / Self::DISSOLVE.as_secs_f32()).min(1.0))
            .unwrap_or(1.0);
        if t >= 1.0 {
            self.since = None;
            self.from = None;
        }
        let t = t * t * (3.0 - 2.0 * t);
        // `a` of `from` carries how strong it was when this dissolve began.
        match (self.from, self.to) {
            (Some(from), Some(to)) => Some((mix(from, to, t), from.a + (1.0 - from.a) * t)),
            (None, Some(to)) => Some((to, t)),
            (Some(from), None) => Some((from, from.a * (1.0 - t))),
            (None, None) => None,
        }
        .filter(|(_, k)| *k > 0.0)
    }
}

/// The design's size of each shape, in points at 100%.
pub fn base_size(style: MiniStyle) -> (f32, f32) {
    match style {
        MiniStyle::Strip => (STRIP_WIDTH, 72.0),
        MiniStyle::Square => (280.0, 280.0),
    }
}

/// A skin's window size at `scale`.
pub fn skin_size(skin: &crate::skin::Skin, scale: f32) -> Size<Pixels> {
    let scale = scale.clamp(0.5, 3.0);
    size(
        px((skin.width * scale).round()),
        px((skin.height * scale).round()),
    )
}

/// The mini player's size for these settings: the chosen skin's, or the strip's or square's.
pub fn player_size(value: &Settings, cx: &App) -> Size<Pixels> {
    match &crate::skin::active(cx).read(cx).skin {
        Some(skin) => skin_size(skin, value.mini_scale),
        None => window_size(value.mini_style, value.mini_scale),
    }
}

pub fn window_size(style: MiniStyle, scale: f32) -> Size<Pixels> {
    let (w, h) = base_size(style);
    let scale = scale.clamp(0.5, 3.0);
    size(px((w * scale).round()), px((h * scale).round()))
}

/// Where a docked mini player goes inside `area` (the screen minus taskbar and menu bar).
pub fn docked_origin(
    area: Bounds<Pixels>,
    window: Size<Pixels>,
    dock: Dock,
) -> Option<Point<Pixels>> {
    let x = area.origin.x + (area.size.width - window.width) / 2.0;
    match dock {
        Dock::Free => None,
        Dock::Top => Some(point(x, area.origin.y + px(8.))),
        Dock::Bottom => Some(point(
            x,
            area.origin.y + area.size.height - window.height - px(8.),
        )),
    }
}

/// A length in the design's points. Every size in the mini player goes through here, and the
/// window's rem size carries the scale, so the whole layout grows and shrinks together.
fn u(points: f32) -> Rems {
    rems(points / 16.0)
}

fn icon(name: &str, points: f32, color: Rgba) -> gpui::Svg {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(u(points))
        .flex_none()
        .text_color(color)
}

/// What a press without moving is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Press {
    /// The cover: back to the library.
    Cover,
    /// The strip's title and artist: open or close the docked queue.
    Title,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    Volume,
    /// Seeking: where the knob is now, from 0 to 1. The jump happens on release.
    Seek(f32),
}

pub struct MiniPlayer {
    /// The colour of the cover playing, dissolving between songs.
    glow_fade: crate::library_window::glow::Fade,
    /// The strip's cover colour, dissolving between songs.
    strip_glow: StripGlow,
    /// The strip's fade, worked out to the pixel.
    strip_fade: crate::library_window::glow::FadeCache,
    focus: FocusHandle,
    playback: Entity<Playback>,
    settings: Entity<SettingsModel>,
    style: MiniStyle,
    scale: f32,
    dock: Dock,
    drag: Drag,
    /// The mouse is over the window (the square raises its controls).
    hovered: bool,
    /// The square's controls are up; `epoch` restarts the animation at each change.
    expanded: bool,
    epoch: usize,
    /// Where the mouse went down on the cover or the strip's title, and which: a release
    /// without moving does what it does there, moving drags the window.
    press: Option<(Point<Pixels>, Press)>,
    /// The strip shows the time left instead of the time gone (a click on the time swaps).
    remaining: bool,
    /// Counts the times the mouse came over the strip: each time the title starts gliding anew.
    hover_epoch: usize,
    /// A skin in place of the strip or the square, and why the chosen one cannot be shown.
    skin: Option<std::rc::Rc<crate::skin::Skin>>,
    skin_error: Option<SharedString>,
    /// The window outline last cut (Windows), and at what size.
    shape_applied: (crate::skin::Shape, Size<Pixels>),
    creator: bool,
    /// The skin's spectrum bars, in dB, while it has some and the music plays.
    spectrum: Vec<f32>,
    _spectrum: Option<Task<()>>,
    _hide: Option<Task<()>>,
    /// Watches for the mouse leaving while it is over the window (see `set_hovered`).
    _leave: Option<Task<()>>,
    /// The strip's bar shows the volume instead of the progress; `volume_epoch` restarts its
    /// fade at each swap. It stays while the mouse is on the speaker or the bar.
    volume_shown: bool,
    volume_epoch: usize,
    over_speaker: bool,
    over_bar: bool,
    _volume_hide: Option<Task<()>>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl MiniPlayer {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        crate::taskbar::install(window, cx);
        let playback = playback(cx);
        let settings = settings(cx);
        let value = settings.read(cx).value.clone();
        platform::keep_on_top(window, value.always_on_top);
        platform::no_system_frame(window);
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe(&playback, |_, _, cx| cx.notify()),
            cx.observe_in(&settings, window, |this, settings, window, cx| {
                let value = settings.read(cx).value.clone();
                this.apply(&value, window, cx);
                cx.notify();
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                this.keep_size(window, cx);
                this.leave_dock_if_moved(window, cx);
                this.sync_queue(window, cx);
            }),
            // The docked queue goes with the strip.
            cx.on_release(|_, cx| crate::windows::sync_strip_queue(None, 1.0, false, cx)),
            cx.observe_in(&crate::skin::active(cx), window, |this, _, window, cx| {
                this.take_skin(window, cx)
            }),
            cx.on_release(|_, cx| crate::playback::playback(cx).read(cx).set_spectrum(false)),
        ];
        cx.defer_in(window, |this: &mut Self, window, cx| {
            this.sync_queue(window, cx)
        });
        // No synced lyrics here: the clock can tick once a second.
        playback.read(cx).set_fine_clock(false);
        cx.defer_in(window, |this: &mut Self, window, cx| {
            this.take_skin(window, cx)
        });
        // Never maximized, never another size than the one chosen (Windows can hand over the
        // maximized state of the library window it replaces).
        cx.defer_in(window, |this: &mut Self, window, cx| {
            this.keep_size(window, cx)
        });
        if value.mini_dock != Dock::Free {
            cx.defer_in(window, |this: &mut Self, window, cx| this.place(window, cx));
        }
        Self {
            glow_fade: Default::default(),
            strip_glow: StripGlow::default(),
            strip_fade: Default::default(),
            focus,
            playback,
            settings,
            style: value.mini_style,
            scale: value.mini_scale,
            dock: value.mini_dock,
            drag: Drag::None,
            hovered: false,
            expanded: false,
            epoch: 0,
            press: None,
            remaining: false,
            hover_epoch: 0,
            skin: None,
            skin_error: None,
            shape_applied: (crate::skin::Shape::Rect, Size::default()),
            creator: false,
            spectrum: Vec::new(),
            _spectrum: None,
            _hide: None,
            _leave: None,
            volume_shown: false,
            volume_epoch: 0,
            over_speaker: false,
            over_bar: false,
            _volume_hide: None,
            _subscriptions: subscriptions,
        }
    }

    /// The window's size now: the skin's, or the strip's or square's.
    fn size_now(&self) -> Size<Pixels> {
        match &self.skin {
            Some(skin) => skin_size(skin, self.scale),
            None => window_size(self.style, self.scale),
        }
    }

    /// The skin changed (chosen, removed, or saved again in creator mode).
    fn take_skin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = crate::skin::active(cx).read(cx);
        let skin = active.skin.clone();
        self.skin_error = active.error.clone();
        self.creator = active.is_creator();
        let before = self.size_now();
        self.skin = skin;
        let wants_spectrum = self.skin.as_ref().is_some_and(|s| {
            s.elements
                .iter()
                .any(|e| matches!(e.kind, crate::skin::Kind::Spectrum { .. }))
        });
        self.run_spectrum(wants_spectrum, cx);
        let after = self.size_now();
        if before != after {
            cx.defer_in(window, move |this, window, cx| {
                window.resize(after);
                this.place(window, cx);
            });
        }
        self.sync_queue(window, cx);
        cx.notify();
    }

    /// The skin's spectrum: 25 pictures a second while it has bars to move.
    fn run_spectrum(&mut self, on: bool, cx: &mut Context<Self>) {
        self.playback.read(cx).set_spectrum(on);
        if !on {
            self._spectrum = None;
            self.spectrum.clear();
            return;
        }
        if self._spectrum.is_some() {
            return;
        }
        self._spectrum = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let Ok(()) = this.update(cx, |this, cx| {
                    let bands = this
                        .skin
                        .as_ref()
                        .and_then(|s| {
                            s.elements.iter().find_map(|e| match e.kind {
                                crate::skin::Kind::Spectrum { bars, .. } => Some(bars),
                                _ => None,
                            })
                        })
                        .unwrap_or(16);
                    let fresh = this.playback.read(cx).spectrum(bands);
                    if this.spectrum.len() != bands {
                        this.spectrum = vec![-84.0; bands];
                    }
                    let mut moved = false;
                    for (shown, new) in this.spectrum.iter_mut().zip(fresh) {
                        let next = if new > *shown {
                            *shown + (new - *shown) * 0.6
                        } else {
                            (*shown - 2.0).max(new)
                        }
                        .max(-84.0);
                        moved |= (next - *shown).abs() > 0.05;
                        *shown = next;
                    }
                    if moved {
                        cx.notify();
                    }
                }) else {
                    break;
                };
            }
        }));
    }

    /// Follows a change in the settings: shape, size, dock, always on top.
    fn apply(&mut self, value: &Settings, window: &mut Window, cx: &mut Context<Self>) {
        platform::keep_on_top(window, value.always_on_top);
        let resized =
            value.mini_style != self.style || (value.mini_scale - self.scale).abs() > 0.001;
        let redocked = value.mini_dock != self.dock;
        self.style = value.mini_style;
        self.scale = value.mini_scale;
        self.dock = value.mini_dock;
        if resized {
            let target = self.size_now();
            cx.defer_in(window, move |this, window, cx| {
                window.resize(target);
                this.place(window, cx);
            });
        } else if redocked {
            cx.defer_in(window, |this, window, cx| this.place(window, cx));
        }
        self.sync_queue(window, cx);
    }

    /// Shows, moves or hides the queue docked to the strip.
    fn sync_queue(&self, window: &Window, cx: &mut Context<Self>) {
        let show = self.skin.is_none()
            && self.style == MiniStyle::Strip
            && self.settings.read(cx).value.strip_queue;
        let strip = show.then(|| platform::frame(window));
        let (scale, above) = (self.scale, self.dock == Dock::Bottom);
        cx.defer(move |cx| crate::windows::sync_strip_queue(strip, scale, above, cx));
    }

    /// The cover: press and move to drag the window, press and release to open the library.
    fn cover_press(
        &self,
        element: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        self.press_or_drag(element, Press::Cover, cx)
    }

    /// Press and move to drag the window; press and release for `what`.
    fn press_or_drag(
        &self,
        element: gpui::Stateful<gpui::Div>,
        what: Press,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        element
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.press = Some((e.position, what));
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, window, _| {
                if let Some((start, _)) = this.press {
                    if e.pressed_button != Some(MouseButton::Left) {
                        this.press = None;
                        return;
                    }
                    let moved = (f32::from(e.position.x - start.x)).abs()
                        + (f32::from(e.position.y - start.y)).abs();
                    if moved > 4.0 {
                        this.press = None;
                        platform::start_drag(window);
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _: &gpui::MouseUpEvent, window, cx| {
                    match this.press.take() {
                        Some((_, Press::Cover)) if what == Press::Cover => {
                            window.dispatch_action(Box::new(ToggleLibrary), cx)
                        }
                        Some((_, Press::Title)) if what == Press::Title => this
                            .settings
                            .update(cx, |s, cx| s.update(cx, |v| v.strip_queue = !v.strip_queue)),
                        _ => {}
                    }
                }),
            )
    }

    /// Puts the window back to its size if something maximized or stretched it.
    fn keep_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.size_now();
        let now = window.bounds().size;
        let off = (f32::from(now.width) - f32::from(target.width)).abs() > 1.0
            || (f32::from(now.height) - f32::from(target.height)).abs() > 1.0;
        if window.is_maximized() || off {
            platform::unmaximize(window);
            cx.defer_in(window, move |this, window, cx| {
                window.resize(target);
                this.place(window, cx);
            });
        }
    }

    /// Moves the window to its dock, if it has one.
    fn place(&self, window: &mut Window, cx: &App) {
        let size = self.size_now();
        let area = platform::work_area(window).or_else(|| window.display(cx).map(|d| d.bounds()));
        if let Some(area) = area
            && let Some(origin) = docked_origin(area, size, self.dock)
        {
            platform::move_to(window, origin);
        }
    }

    /// Dragging a docked player away frees it.
    fn leave_dock_if_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dock == Dock::Free {
            return;
        }
        let Some(area) = platform::work_area(window) else {
            return;
        };
        let bounds = window.bounds();
        if let Some(origin) = docked_origin(area, bounds.size, self.dock) {
            let dx = (f32::from(bounds.origin.x) - f32::from(origin.x)).abs();
            let dy = (f32::from(bounds.origin.y) - f32::from(origin.y)).abs();
            if dx > 24.0 || dy > 24.0 {
                self.dock = Dock::Free;
                self.settings
                    .update(cx, |s, cx| s.update(cx, |v| v.mini_dock = Dock::Free));
            }
        }
    }

    fn set_hovered(&mut self, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        if hovered && !self.hovered {
            self.hover_epoch += 1;
        }
        self.hovered = hovered;
        if hovered {
            self._hide = None;
            self.set_expanded(true, cx);
            // gpui on Windows does not always hear the mouse leave: look where it is.
            if self._leave.is_none() && platform::cursor_inside(window).is_some() {
                self._leave = Some(cx.spawn_in(window, async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(150))
                            .await;
                        let Ok(watching) = this.update_in(cx, |this, window, cx| {
                            if !this.hovered {
                                this._leave = None;
                                return false;
                            }
                            if platform::cursor_inside(window) == Some(false) {
                                this._leave = None;
                                this.set_hovered(false, window, cx);
                                return false;
                            }
                            true
                        }) else {
                            break;
                        };
                        if !watching {
                            break;
                        }
                    }
                }));
            }
            return;
        }
        // A moment before lowering, so brushing the edge does not make it jump.
        self._hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let _ = this.update(cx, |this, cx| {
                if !this.hovered {
                    this.set_expanded(false, cx);
                }
            });
        }));
    }

    /// The strip's bar shows the volume.
    fn show_volume(&mut self, cx: &mut Context<Self>) {
        self._volume_hide = None;
        if !self.volume_shown {
            self.volume_shown = true;
            self.volume_epoch += 1;
            cx.notify();
        }
    }

    /// Back to the progress after `delay`, unless by then the mouse is on the speaker or the
    /// bar, or the volume is being dragged.
    fn hide_volume_later(&mut self, delay: Duration, cx: &mut Context<Self>) {
        if !self.volume_shown {
            return;
        }
        self._volume_hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| {
                let busy = this.over_speaker || this.over_bar || this.drag == Drag::Volume;
                if !busy && this.volume_shown {
                    this.volume_shown = false;
                    this.volume_epoch += 1;
                    cx.notify();
                }
            });
        }));
    }

    fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if self.expanded != expanded {
            self.expanded = expanded;
            self.epoch += 1;
            cx.notify();
        }
    }

    fn progress(&self, cx: &Context<Self>) -> f32 {
        if let Drag::Seek(fraction) = self.drag {
            return fraction;
        }
        self.playback.read(cx).shown_progress()
    }

    fn slide_volume(&mut self, event: SlideEvent, cx: &mut Context<Self>) {
        let (SlideEvent::Move(at) | SlideEvent::End(at)) = event;
        self.drag = match event {
            SlideEvent::Move(_) => Drag::Volume,
            SlideEvent::End(_) => Drag::None,
        };
        self.playback.update(cx, |p, cx| p.set_volume(at, cx));
        if matches!(event, SlideEvent::End(_)) {
            save_volume(cx);
            self.hide_volume_later(VOLUME_LINGER, cx);
        }
        cx.notify();
    }

    fn slide_seek(&mut self, event: SlideEvent, cx: &mut Context<Self>) {
        if self
            .playback
            .read(cx)
            .shown_now()
            .and_then(|n| n.duration)
            .is_none()
        {
            return;
        }
        match event {
            SlideEvent::Move(at) => self.drag = Drag::Seek(at),
            SlideEvent::End(at) => {
                self.drag = Drag::None;
                self.playback.update(cx, |p, cx| p.seek_fraction(at, cx));
            }
        }
        cx.notify();
    }

    fn open_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = window.bounds().origin + event.position;
        let area = platform::work_area(window).or_else(|| window.display(cx).map(|d| d.bounds()));
        cx.defer(move |cx| mini_menu::open(at, area, cx));
    }
}

impl Render for MiniPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The rem carries the scale: every length below is in design points through `u`.
        window.set_rem_size(px(16.0 * self.scale));
        let theme = Theme::current(window, cx);
        let shape = match &self.skin {
            Some(skin) => skin.shape.clone(),
            // LumiFi's strip is a rounded bar drawn in a transparent window, with smooth edges: no
            // cut-out shape (Windows cuts with hard, pixelated edges).
            None => crate::skin::Shape::Rect,
        };
        let size = window.bounds().size;
        if (shape.clone(), size) != self.shape_applied
            && (shape != crate::skin::Shape::Rect
                || self.shape_applied.0 != crate::skin::Shape::Rect)
        {
            if let Some(skin) = &self.skin {
                platform::set_shape(window, &shape, skin.width, skin.height);
            } else {
                let (w, h) = base_size(self.style);
                platform::set_shape(window, &shape, w, h);
            }
        }
        self.shape_applied = (shape, size);
        if let Some(skin) = self.skin.clone() {
            return self.render_skin(&skin, &theme, window, cx);
        }
        self.render_own(&theme, window, cx)
    }
}

impl MiniPlayer {
    /// LumiFi's own strip or square.
    fn render_own(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *theme;
        let content = match self.style {
            MiniStyle::Strip => self.render_strip(&theme, window, cx),
            MiniStyle::Square if self.is_tiny() => self.render_tiny(&theme, cx),
            MiniStyle::Square => self.render_square(&theme, cx),
        };
        // The strip paints the cover's colours itself.
        let glow = if self.is_tiny() || self.style == MiniStyle::Strip {
            Vec::new()
        } else {
            let strength = crate::library_window::glow::strength(
                crate::settings::settings(cx).read(cx).value.glow_level(),
                theme.dark,
            );
            let now = crate::library_window::glow::playing(&self.playback, cx);
            self.glow_fade.under = Some(theme.ground);
            self.glow_fade.layers(now, strength, window)
        };
        let radius = if self.style == MiniStyle::Strip {
            STRIP_RADIUS
        } else {
            16.
        };
        div()
            .id("mini-player")
            .key_context(PLAYER_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            // The window is transparent: the rounded corners are drawn, smooth. The square keeps
            // straight corners off macOS, as before.
            .when(
                cfg!(target_os = "macos") || self.style == MiniStyle::Strip,
                |root| root.rounded(u(radius)),
            )
            .bg(match self.style {
                MiniStyle::Strip => theme.surface,
                MiniStyle::Square => theme.ground,
            })
            .text_color(theme.text)
            .font_family(crate::theme::ui_font(cx))
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                this.set_hovered(*hovered, window, cx)
            }))
            // Back over the window after a leave gpui did not hear: no hover event comes.
            .on_mouse_move(cx.listener(|this, _: &gpui::MouseMoveEvent, window, cx| {
                if !this.hovered {
                    this.set_hovered(true, window, cx)
                }
            }))
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                let delta = event.delta;
                this.playback.update(cx, |p, cx| p.wheel_volume(delta, cx));
                save_volume(cx);
                // The strip shows the level on its bar for a moment.
                if this.style == MiniStyle::Strip {
                    this.show_volume(cx);
                    this.hide_volume_later(Duration::from_millis(1200), cx);
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                if !crate::skin::take_dropped(&paths, cx) {
                    this.playback.update(cx, |p, cx| p.open_paths(paths, cx));
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::open_menu))
            // The colour of the cover playing, as in the library.
            .children(glow)
            // Behind everything: pressing on any empty spot moves the window. Buttons and sliders
            // sit above it and keep their clicks.
            .child(div().id("drag-layer").absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                |_: &MouseDownEvent, window, _| {
                    platform::start_drag(window);
                },
            ))
            .child(content)
            .into_any_element()
    }
}

/// A clickable icon that keeps its click (the window does not start moving under it).
fn button(
    id: &'static str,
    width: f32,
    height: f32,
    child: impl IntoElement,
    action: impl gpui::Action + Clone,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(u(width))
        .h(u(height))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(child)
        .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
}

impl MiniPlayer {
    /// The cover, with its own corners: gpui clips only to rectangles.
    fn cover(&self, radius: gpui::Pixels, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        match self
            .playback
            .read(cx)
            .shown_now()
            .and_then(|n| n.cover.clone())
        {
            Some(cover) => img(cover)
                .size_full()
                .rounded(radius)
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .size_full()
                .rounded(radius)
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.accent)
                .child(
                    icon("waves", 0., theme.on_accent)
                        .w(gpui::relative(0.7))
                        .h(gpui::relative(0.7)),
                )
                .into_any_element(),
        }
    }

    fn titles(&self, cx: &Context<Self>) -> (SharedString, SharedString) {
        let playback = self.playback.read(cx);
        // Played by another device: which one, as in the library.
        if let Some(elsewhere) = playback.elsewhere() {
            let device = &elsewhere.device;
            return match playback.shown_now() {
                Some(now) => {
                    let artist = now.artist.clone().unwrap_or_else(|| now.subtitle.clone());
                    (
                        now.title.clone(),
                        crate::tr!(
                            "{artist} · su {device}",
                            "{artist} · on {device}",
                            "{artist} · em {device}",
                            "{artist} · sur {device}",
                            "{artist} · auf {device}",
                            "{artist} · en {device}"
                        )
                        .into(),
                    )
                }
                None => (
                    crate::i18n::t("Spotify").into(),
                    crate::tr!(
                        "In riproduzione su {device}",
                        "Playing on {device}",
                        "Tocando em {device}",
                        "En lecture sur {device}",
                        "Läuft auf {device}",
                        "Sonando en {device}"
                    )
                    .into(),
                ),
            };
        }
        match playback.shown_now() {
            Some(now) => (
                now.title.clone(),
                now.artist.clone().unwrap_or_else(|| now.subtitle.clone()),
            ),
            None => (
                crate::i18n::t("Nessun brano").into(),
                crate::i18n::t("Scegli qualcosa nella libreria").into(),
            ),
        }
    }

    fn play_button(
        &self,
        size: f32,
        icon_size: f32,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let paused = self.playback.read(cx).shown_paused();
        button(
            "play",
            size,
            size,
            icon(
                if paused { "play" } else { "pause" },
                icon_size,
                theme.on_accent,
            ),
            TogglePlay,
        )
        .rounded_full()
        .bg(theme.accent)
        .shadow(crate::widgets::accent_halo(theme, size * 0.4))
    }

    /// The volume slider of the design: a 4-point track with a round knob.
    fn volume_slider(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let volume = if playback.shown_muted() {
            0.0
        } else {
            playback.shown_volume()
        };
        let this = cx.entity().downgrade();
        slider(
            "volume",
            self.drag == Drag::Volume,
            div()
                .w_full()
                .h(u(20.))
                .flex()
                .items_center()
                .child(knob_track(volume, theme.track, theme.text)),
            move |event, _, cx| {
                let _ = this.update(cx, |this, cx| this.slide_volume(event, cx));
            },
        )
    }

    fn mute_button(&self, points: f32, theme: &Theme, cx: &Context<Self>) -> impl IntoElement {
        let muted = self.playback.read(cx).shown_muted();
        button(
            "mute",
            points + 8.,
            points + 8.,
            icon(
                if muted { "volume-off" } else { "volume" },
                points,
                theme.muted,
            ),
            ToggleMute,
        )
    }

    fn pin_button(&self, theme: &Theme, color_off: Rgba, cx: &Context<Self>) -> impl IntoElement {
        let on = self.settings.read(cx).value.always_on_top;
        button(
            "pin",
            28.,
            28.,
            icon("pin", 14., if on { theme.accent } else { color_off }),
            ToggleOnTop,
        )
    }

    /// The progress bar. Drag to seek.
    fn progress_view(
        &self,
        height: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let progress = match self.drag {
            Drag::Seek(at) => at,
            _ => self.progress(cx),
        };
        // A small round knob follows the orange part.
        let content = div()
            .h(u(height))
            .flex()
            .items_center()
            .child(knob_track_sized(progress, theme.track, theme.accent, 10.));
        let this = cx.entity().downgrade();
        slider(
            "progress",
            matches!(self.drag, Drag::Seek(_)),
            content,
            move |event, _, cx| {
                let _ = this.update(cx, |this, cx| this.slide_seek(event, cx));
            },
        )
    }

    fn times(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let total = playback.shown_now().and_then(|n| n.duration);
        let position = match (self.drag, total) {
            (Drag::Seek(at), Some(total)) => total.mul_f32(at),
            _ => playback.shown_position(),
        };
        div()
            .flex()
            .justify_between()
            .text_size(u(10.5))
            .text_color(theme.muted)
            .child(format_time(position))
            .child(total.map(format_time).unwrap_or_else(|| "–:––".into()))
    }

    // The strip -------------------------------------------------------------------------------

    fn render_strip(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The bar "N2" (approved 3/12), 560 × 72 points: the theme's surface with the cover's
        // colour as a glow from behind the cover; a square cover with round corners; title,
        // artist and a real progress bar with the time; the speaker; then shuffle, previous,
        // play, next and repeat, always in the same place. A click on the speaker (or the wheel)
        // turns the bar beside it into the volume's. A click on the title opens the queue.
        let (title, artist) = self.titles(cx);
        let playback = self.playback.read(cx);
        let paused = playback.shown_paused();
        let shuffled = playback.shown_shuffled();
        let repeat = playback.repeat();
        let muted = playback.shown_muted();
        let volume = if muted { 0.0 } else { playback.shown_volume() };
        let progress = match self.drag {
            Drag::Seek(at) => at,
            _ => self.progress(cx),
        };
        let total = playback.shown_now().and_then(|n| n.duration);
        let gone = match (self.drag, total) {
            (Drag::Seek(at), Some(total)) => total.mul_f32(at),
            _ => playback.shown_position(),
        };
        let time_label: SharedString = match (self.remaining, total) {
            (true, Some(total)) => format!("−{}", format_time(total.saturating_sub(gone))).into(),
            _ => format_time(gone).into(),
        };
        // The cover's colour, when the setting is on and it is known.
        let glow_level = self.settings.read(cx).value.glow_level();
        let glow = crate::library_window::glow::playing(&self.playback, cx)
            .filter(|_| glow_level > 0)
            .and_then(|(path, cover)| {
                crate::library_window::glow::colours(
                    crate::library_window::glow::key_of(&path),
                    move || cover.bytes.clone(),
                )
            })
            .map(|[a, _]| Rgba::from(a));
        let (glow_alpha, base) = (STRIP_GLOW_ALPHA, theme.surface);
        // It dissolves from the last song's colour: `strength` scales the glow while it fades.
        let level = crate::library_window::glow::edge_level(glow_level);
        let glow = self
            .strip_glow
            .at(glow, window)
            .map(|(colour, strength)| (colour, strength * level));
        let cover_image = playback.shown_now().and_then(|n| n.cover.clone());
        // What is under a point of the strip, `x` points from the left: the surface with the glow
        // fading over it. The title's soft edges are painted in this colour.
        // The colour comes in from the left as on the library's bar: as strong as white, full
        // for a while, then a soft fade.
        let glow_layers: Vec<crate::library_window::glow::Layer> = glow
            .map(|(glow, strength)| {
                crate::library_window::glow::edge_layers(
                    glow,
                    crate::library_window::glow::edge_drawn(glow_alpha, strength),
                    STRIP_GLOW_END,
                    crate::tune::value("white_hold", 0.6),
                    false,
                )
            })
            .unwrap_or_default();
        let ground_at = |x: f32| match glow {
            Some((glow, _)) => mix(
                base,
                glow,
                crate::library_window::glow::layers_alpha_at(&glow_layers, x / STRIP_WIDTH),
            ),
            None => base,
        };
        // Dark text where the colour behind it is light.
        let ink = match glow {
            Some((glow, strength)) => crate::library_window::glow::ink_on(
                theme,
                glow,
                crate::library_window::glow::edge_drawn(glow_alpha, strength),
            ),
            None => *theme,
        };
        let (text, soft) = (theme.text, theme.muted);

        // Hover: every moving part follows `shown`, 0 (resting) to 1 (under the mouse).
        let expanded = self.expanded;
        let settled = self.epoch == 0;
        let shown = move |t: f32| match (settled, expanded) {
            (true, _) => 0.0,
            (false, true) => t,
            (false, false) => 1.0 - t,
        };
        let motion = || Animation::new(Duration::from_millis(280)).with_easing(ease_out);
        let epoch = self.epoch;

        // The title glides like a ticker when it does not fit its room, with soft edges.
        let font_size = px(14.0 * self.scale);
        let ui = gpui::font(crate::theme::text_font());
        let runs = [gpui::TextRun {
            len: title.len(),
            font: gpui::Font {
                weight: FontWeight::BOLD,
                ..ui
            },
            color: text.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        let text_width = f32::from(
            window
                .text_system()
                .shape_line(title.clone(), font_size, &runs, None)
                .width,
        );
        let room_points = STRIP_TEXT_ROOM;
        let room = room_points * self.scale;
        let overflow = text_width - room > 0.5;
        let title_line = || {
            div()
                .flex_none()
                .whitespace_nowrap()
                .font_weight(FontWeight::BOLD)
                .child(title.clone())
        };
        let title_view = if overflow && !crate::widgets::plain() {
            let gap = 40.0 * self.scale;
            let cycle = text_width + gap;
            let pause = 1.6;
            let glide = cycle / (32.0 * self.scale);
            let total_s = pause + glide;
            let animation = Animation::new(Duration::from_secs_f32(total_s));
            let animation = if self.hovered {
                animation.repeat()
            } else {
                animation
            };
            let start = pause / total_s;
            div()
                .flex()
                .relative()
                .child(title_line())
                .child(div().flex_none().w(px(gap)))
                .child(title_line())
                .with_animation(
                    SharedString::from(format!(
                        "marquee-{title}-{}-{room_points}",
                        self.hover_epoch
                    )),
                    animation,
                    move |el, t| {
                        // Smooth start and stop, steady in the middle.
                        let m = ((t - start) / (1.0 - start)).clamp(0.0, 1.0);
                        let m = m * m * (3.0 - 2.0 * m);
                        el.left(px(-cycle * m))
                    },
                )
                .into_any_element()
        } else {
            title_line().into_any_element()
        };
        let text_left = STRIP_PAD_LEFT + STRIP_COVER + STRIP_COVER_GAP;
        let edge = |left: bool| {
            let at = if left {
                ground_at(text_left)
            } else {
                ground_at(text_left + room_points)
            };
            let clear = Rgba { a: 0.0, ..at };
            let (from, to) = if left { (at, clear) } else { (clear, at) };
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(u(12.))
                .map(|d| if left { d.left_0() } else { d.right_0() })
                .bg(gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(from, 0.),
                    gpui::linear_color_stop(to, 1.),
                ))
        };

        // A round icon button; lit ones (shuffle, repeat on) are bright with a dot under.
        let hover_bg = theme.hover;
        let round = move |id: &'static str, name: &'static str, width: f32, lit: Option<bool>| {
            let on = lit.unwrap_or(true);
            // The two that skip are filled: a little bigger, to weigh as much as play.
            let size = if matches!(name, "previous" | "next") {
                19.
            } else {
                16.
            };
            div()
                .id(id)
                .w(u(width))
                .h(u(30.))
                .flex_none()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(move |d| d.bg(hover_bg))
                .active(|d| d.opacity(0.6))
                .child(icon(name, size, if on { text } else { soft }))
                .when(lit == Some(true), |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom(u(2.))
                            .left(u(width / 2. - 2.))
                            .size(u(4.))
                            .rounded_full()
                            .bg(text),
                    )
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let repeat_icon = if repeat == Repeat::One {
            "repeat-one"
        } else {
            "repeat"
        };
        let cover_group = SharedString::from("strip-cover");

        // The progress: a real bar under the title, with a knob under the mouse. Drag to seek.
        let this = cx.entity().downgrade();
        let seek = slider(
            "progress",
            matches!(self.drag, Drag::Seek(_)),
            div().h(u(12.)).flex().items_center().child(
                div()
                    .w_full()
                    .h(u(3.))
                    .rounded(u(1.5))
                    .bg(Rgba { a: 0.16, ..text })
                    .relative()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(progress.clamp(0.0, 1.0)))
                            .rounded(u(1.5))
                            .bg(text),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(u(1.5))
                            .left(gpui::relative(progress.clamp(0.0, 1.0)))
                            .rounded_full()
                            .bg(text)
                            .with_animation(("strip-knob", epoch), motion(), move |el, t| {
                                let size = 9. * shown(t);
                                el.size(u(size)).mt(u(-size / 2.)).ml(u(-size / 2.))
                            }),
                    ),
            ),
            move |event, _, cx| {
                let _ = this.update(cx, |this, cx| this.slide_seek(event, cx));
            },
        );

        // The volume: a click on the speaker, or turning the wheel, makes the bar under the
        // title the volume's, with the level in place of the time (a click on it mutes).
        let this = cx.entity().downgrade();
        let volume_bar = slider(
            "volume",
            self.drag == Drag::Volume,
            div().h(u(12.)).flex().items_center().child(
                div()
                    .w_full()
                    .h(u(3.))
                    .rounded(u(1.5))
                    .bg(Rgba { a: 0.16, ..text })
                    .relative()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(volume.clamp(0.0, 1.0)))
                            .rounded(u(1.5))
                            .bg(text),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(u(1.5))
                            .left(gpui::relative(volume.clamp(0.0, 1.0)))
                            .size(u(9.))
                            .mt(u(-4.5))
                            .ml(u(-4.5))
                            .rounded_full()
                            .bg(text),
                    ),
            ),
            move |event, _, cx| {
                let _ = this.update(cx, |this, cx| this.slide_volume(event, cx));
            },
        );
        let volume_label: SharedString = if muted {
            crate::i18n::t("Muto").into()
        } else {
            format!("{}%", (volume * 100.0).round() as u32).into()
        };
        let speaker = round(
            "mute",
            if muted { "volume-off" } else { "volume" },
            30.,
            None,
        )
        // A click opens the volume on the bar (another click closes it); just passing over does
        // nothing. Muting is on the level beside the bar, or the M key.
        .on_hover(cx.listener(|this, over: &bool, _, cx| {
            this.over_speaker = *over;
            if !*over {
                this.hide_volume_later(VOLUME_LINGER, cx);
            }
        }))
        .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            if this.volume_shown {
                this._volume_hide = None;
                this.volume_shown = false;
                this.volume_epoch += 1;
                cx.notify();
            } else {
                this.show_volume(cx);
            }
        }));
        // The row under the artist: progress, or the volume while it is asked for. The new one
        // fades in.
        let volume_mode = self.volume_shown;
        let first_row = self.volume_epoch == 0;
        let bar_row = div()
            .id("strip-bar-row")
            .mt(u(3.))
            .flex()
            .items_center()
            .gap(u(7.))
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                this.over_bar = *over;
                if !*over {
                    this.hide_volume_later(VOLUME_LINGER, cx);
                }
            }))
            .map(|row| {
                if volume_mode {
                    row.child(div().flex_1().min_w_0().child(volume_bar)).child(
                        // A click mutes and unmutes.
                        div()
                            .id("strip-volume-level")
                            .flex_none()
                            .min_w(u(26.))
                            .flex()
                            .justify_end()
                            .text_size(u(10.5))
                            .text_color(soft)
                            .cursor_pointer()
                            .hover(move |d| d.text_color(text))
                            .child(volume_label)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(ToggleMute), cx)
                            }),
                    )
                } else {
                    row.child(div().flex_1().min_w_0().child(seek)).child(
                        // A click swaps time gone and time left.
                        div()
                            .id("strip-time")
                            .flex_none()
                            .min_w(u(26.))
                            .flex()
                            .justify_end()
                            .text_size(u(10.5))
                            .text_color(soft)
                            .cursor_pointer()
                            .child(time_label)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                                this.remaining = !this.remaining;
                                cx.notify();
                            })),
                    )
                }
            })
            .with_animation(
                ("strip-bar-row", self.volume_epoch),
                Animation::new(Duration::from_millis(180)).with_easing(ease_out),
                move |el, t| el.opacity(if first_row { 1.0 } else { t }),
            );

        let mut strip = div()
            .absolute()
            .inset_0()
            .rounded(u(STRIP_RADIUS))
            .overflow_hidden()
            .border_1()
            .border_color(theme.hairline)
            .flex()
            .items_center()
            .pl(u(STRIP_PAD_LEFT))
            .pr(u(STRIP_PAD_RIGHT));
        // The glow, from behind the cover: worked out to the pixel once the colour has settled
        // (no steps), the screen's gradient meanwhile.
        let fade = glow.and_then(|_| {
            let scale = window.scale_factor();
            let size = window.viewport_size();
            let width = (f32::from(size.width) * scale).round() as u32;
            let height = (f32::from(size.height) * scale).round() as u32;
            self.strip_fade
                .get(&glow_layers, Some(theme.surface), width, height, window, cx)
        });
        if let Some(picture) = fade {
            strip = strip.child(
                img(picture)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(u(STRIP_RADIUS))
                    .object_fit(ObjectFit::Fill),
            );
        } else if let Some((glow, strength)) = glow {
            strip = strip.child(div().absolute().inset_0().rounded(u(STRIP_RADIUS)).bg(
                gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(
                        Rgba {
                            a: crate::library_window::glow::edge_drawn(glow_alpha, strength),
                            ..glow
                        },
                        0.,
                    ),
                    gpui::linear_color_stop(Rgba { a: 0.0, ..glow }, STRIP_GLOW_END),
                ),
            ));
        }
        strip
            // The cover: square with round corners; under the mouse it shows the way back to
            // the library (click), and dragging it moves the window.
            .child(
                self.cover_press(
                    div()
                        .id("strip-cover")
                        .group(cover_group.clone())
                        .relative()
                        .flex_none()
                        .size(u(STRIP_COVER))
                        .mr(u(STRIP_COVER_GAP))
                        .rounded(u(12.))
                        .overflow_hidden()
                        .shadow_md()
                        .child(match cover_image {
                            // The image itself takes the corners: the box alone does not clip it.
                            Some(cover) => img(cover)
                                .size_full()
                                .rounded(u(12.))
                                .object_fit(ObjectFit::Cover)
                                .into_any_element(),
                            None => div()
                                .size_full()
                                .rounded(u(12.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(theme.accent)
                                .child(icon("waves", 26., theme.on_accent))
                                .into_any_element(),
                        })
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(u(12.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(gpui::rgba(0x00000080))
                                .opacity(0.)
                                .group_hover(cover_group, |s| s.opacity(1.))
                                .child(icon("expand", 18., gpui::rgb(0xffffff))),
                        ),
                    cx,
                ),
            )
            // Title, artist, progress.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    // Title and artist: a click opens the queue docked under the strip (and
                    // closes it); pressing and moving still drags the window.
                    .child(
                        self.press_or_drag(
                            div()
                                .id("strip-titles")
                                .mx(u(-6.))
                                .px(u(6.))
                                .rounded(u(8.))
                                // Lit under the mouse; only while the strip knows the mouse is
                                // on it, so it goes out even where gpui misses the mouse leaving.
                                .when(self.hovered, |d| d.hover(move |d| d.bg(hover_bg)))
                                .flex()
                                .flex_col()
                                .child(
                                    // Two points lower than its box: closer to the artist, centred by eye.
                                    div()
                                        .w_full()
                                        .h(u(19.))
                                        .relative()
                                        .top(u(2.))
                                        .overflow_hidden()
                                        .text_size(u(14.))
                                        .line_height(u(19.))
                                        .text_color(ink.text)
                                        .child(title_view)
                                        .when(overflow, |d| d.child(edge(true)).child(edge(false))),
                                )
                                .child(
                                    div()
                                        .text_size(u(12.))
                                        .line_height(u(16.))
                                        .text_color(ink.muted)
                                        .truncate()
                                        .child(artist),
                                ),
                            Press::Title,
                            cx,
                        ),
                    )
                    .child(bar_row),
            )
            // Two groups that never change: the speaker, by the bar it turns into the volume;
            // then playing (shuffle, previous, play, next, repeat). Buttons touch inside a group.
            .child(div().flex_none().w(u(STRIP_TEXT_GAP)))
            .child(speaker)
            .child(div().flex_none().w(u(STRIP_GROUP_GAP)))
            .child(
                round("shuffle", "shuffle", STRIP_BUTTON, Some(shuffled))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleShuffle), cx)),
            )
            .child(
                round("previous", "previous", STRIP_BUTTON, None)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(Previous), cx)),
            )
            .child(
                button(
                    "play",
                    STRIP_PLAY,
                    STRIP_PLAY,
                    icon(if paused { "play" } else { "pause" }, 19., theme.surface),
                    TogglePlay,
                )
                .mx(u(STRIP_PLAY_MARGIN))
                .rounded_full()
                .hover(|d| d.opacity(0.9))
                .active(|d| d.opacity(0.7))
                .bg(text),
            )
            .child(
                round("next", "next", STRIP_BUTTON, None)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(Next), cx)),
            )
            .child(
                round(
                    "repeat",
                    repeat_icon,
                    STRIP_BUTTON,
                    Some(repeat != Repeat::Off),
                )
                .on_click(|_, window, cx| window.dispatch_action(Box::new(CycleRepeat), cx)),
            )
            .into_any_element()
    }

    // The smallest square (50%): only the cover; controls in a small bar under the mouse ------

    fn is_tiny(&self) -> bool {
        self.skin.is_none() && self.style == MiniStyle::Square && self.scale < 0.6
    }

    fn render_tiny(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let paused = self.playback.read(cx).shown_paused();
        let white = gpui::rgb(0xffffff);
        div()
            .absolute()
            .inset_0()
            // A click on the cover goes back to the library; dragging elsewhere moves the window.
            .child(
                self.cover_press(
                    div()
                        .id("tiny-cover")
                        .absolute()
                        .inset_0()
                        .child(self.cover(px(0.), theme, cx)),
                    cx,
                ),
            )
            .when(self.hovered, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(u(16.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .h(u(64.))
                                .px(u(10.))
                                .flex()
                                .items_center()
                                .gap(u(6.))
                                .rounded_full()
                                .bg(gpui::rgba(0x0b0b0cd9))
                                .child(button(
                                    "previous",
                                    48.,
                                    56.,
                                    icon("previous", 28., white),
                                    Previous,
                                ))
                                .child(
                                    button(
                                        "play",
                                        52.,
                                        52.,
                                        icon(
                                            if paused { "play" } else { "pause" },
                                            24.,
                                            theme.on_accent,
                                        ),
                                        TogglePlay,
                                    )
                                    .rounded_full()
                                    .bg(theme.accent),
                                )
                                .child(button("next", 48., 56., icon("next", 28., white), Next)),
                        ),
                )
                // Quits LumiFi.
                .child(
                    div().absolute().top(u(14.)).right(u(14.)).child(
                        button("quit", 44., 44., icon("close", 20., white), Quit)
                            .rounded(u(12.))
                            .bg(gpui::rgba(0x0b0b0cd9)),
                    ),
                )
            })
            .into_any_element()
    }

    // The square ------------------------------------------------------------------------------

    fn render_square(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (title, artist) = self.titles(cx);
        let playback = self.playback.read(cx);
        let subtitle = match playback.shown_now() {
            Some(now) => now.subtitle.clone(),
            None => artist,
        };
        let shuffle = if playback.shown_shuffled() {
            theme.accent
        } else {
            theme.muted
        };
        let (repeat_icon, repeat_color) = match playback.repeat() {
            Repeat::Off => ("repeat", theme.muted),
            Repeat::All => ("repeat", theme.accent),
            Repeat::One => ("repeat-one", theme.accent),
        };
        let volume = if playback.shown_muted() {
            0
        } else {
            (playback.shown_volume() * 100.0).round() as u32
        };
        let chip = gpui::rgba(0x080809a8);
        let white = gpui::rgb(0xffffff);
        let expanded = self.expanded;

        // Times, controls and volume: they rise with the mouse and sink a moment after it leaves.
        let extra = div()
            .overflow_hidden()
            .flex()
            .flex_col()
            .pt(u(4.))
            .gap(u(7.))
            .child(self.times(theme, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(button(
                        "shuffle",
                        30.,
                        32.,
                        icon("shuffle", 15., shuffle),
                        ToggleShuffle,
                    ))
                    .child(button(
                        "previous",
                        34.,
                        36.,
                        icon("previous", 19., theme.text),
                        Previous,
                    ))
                    .child(self.play_button(42., 17., theme, cx))
                    .child(button(
                        "next",
                        34.,
                        36.,
                        icon("next", 19., theme.text),
                        Next,
                    ))
                    .child(button(
                        "repeat",
                        30.,
                        32.,
                        icon(repeat_icon, 15., repeat_color),
                        CycleRepeat,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .text_color(theme.muted)
                    .child(self.mute_button(14., theme, cx))
                    .child(div().flex_1().child(self.volume_slider(theme, cx)))
                    .child(
                        div()
                            .w(u(22.))
                            .flex()
                            .justify_end()
                            .text_size(u(10.5))
                            .child(volume.to_string()),
                    ),
            )
            .with_animation(
                ("square-extra", self.epoch),
                Animation::new(Duration::from_millis(200)).with_easing(gpui::ease_in_out),
                move |el, t| {
                    let t = if expanded { t } else { 1.0 - t };
                    el.h(u(SQUARE_EXTRA * t)).opacity(t)
                },
            );

        div()
            .absolute()
            .inset_0()
            // The cover fills the window: drag it to move the window, click it for the library.
            .child(
                self.cover_press(
                    div()
                        .id("square-cover")
                        .absolute()
                        .inset_0()
                        .child(self.cover(px(0.), theme, cx)),
                    cx,
                ),
            )
            .when(expanded, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(u(10.))
                        .right(u(10.))
                        .flex()
                        .gap(u(6.))
                        .child(
                            div()
                                .rounded(u(8.))
                                .bg(chip)
                                .child(self.pin_button(theme, white, cx)),
                        )
                        .child(
                            button(
                                "settings",
                                28.,
                                28.,
                                icon("settings", 14., white),
                                OpenSettings,
                            )
                            .rounded(u(8.))
                            .bg(chip),
                        )
                        .child(
                            button(
                                "library",
                                28.,
                                28.,
                                icon("expand", 14., white),
                                ToggleLibrary,
                            )
                            .rounded(u(8.))
                            .bg(chip),
                        )
                        // Quits LumiFi.
                        .child(
                            button("quit", 28., 28., icon("close", 12., white), Quit)
                                .rounded(u(8.))
                                .bg(chip),
                        ),
                )
            })
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .pt(u(8.))
                    .px(u(12.))
                    .pb(u(8.))
                    .bg(theme.scrim)
                    .flex()
                    .flex_col()
                    .gap(u(3.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(u(1.))
                            .child(
                                div()
                                    .text_size(u(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(u(11.))
                                    .text_color(theme.muted)
                                    .truncate()
                                    .child(subtitle),
                            ),
                    )
                    .child(self.progress_view(16., theme, cx))
                    .child(extra),
            )
            .into_any_element()
    }
}

/// A 4-point bar with a 12-point round knob at `fraction`.
fn knob_track(fraction: f32, track: Rgba, fill: Rgba) -> impl IntoElement {
    knob_track_sized(fraction, track, fill, 12.)
}

/// A 4-point bar with a round knob of `knob` points at `fraction`.
fn knob_track_sized(fraction: f32, track: Rgba, fill: Rgba, knob: f32) -> impl IntoElement {
    let fraction = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(u(4.))
        .rounded(u(2.))
        .bg(track)
        .relative()
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction))
                .rounded(u(2.))
                .bg(fill),
        )
        .child(
            div()
                .absolute()
                .top(u(2. - knob / 2.))
                .left(gpui::relative(fraction))
                .ml(u(-knob / 2.))
                .size(u(knob))
                .rounded_full()
                .bg(fill),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smallest_square_is_half_size() {
        let size = window_size(MiniStyle::Square, 0.5);
        assert_eq!((size.width, size.height), (px(140.), px(140.)));
    }

    #[test]
    fn docks_centre_on_the_work_area() {
        let area = Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1040.)));
        let window = size(px(480.), px(72.));
        assert_eq!(
            docked_origin(area, window, Dock::Top),
            Some(point(px(720.), px(8.)))
        );
        assert_eq!(
            docked_origin(area, window, Dock::Bottom),
            Some(point(px(720.), px(960.)))
        );
        assert_eq!(docked_origin(area, window, Dock::Free), None);
    }
}
