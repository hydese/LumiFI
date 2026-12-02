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

/// The design's size of each shape, in points at 100%.
pub fn base_size(style: MiniStyle) -> (f32, f32) {
    match style {
        MiniStyle::Strip => (480.0, 72.0),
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
    /// Where the mouse went down on the cover: a release without moving goes back to the
    /// library, moving drags the window.
    press: Option<Point<Pixels>>,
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
        element
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.press = Some(e.position);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, window, _| {
                if let Some(start) = this.press {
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
                cx.listener(|this, _: &gpui::MouseUpEvent, window, cx| {
                    if this.press.take().is_some() {
                        window.dispatch_action(Box::new(ToggleLibrary), cx);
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

    fn set_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if hovered && !self.hovered {
            self.hover_epoch += 1;
        }
        self.hovered = hovered;
        if hovered {
            self._hide = None;
            self.set_expanded(true, cx);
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
        self.playback.read(cx).progress()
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
        }
        cx.notify();
    }

    fn slide_seek(&mut self, event: SlideEvent, cx: &mut Context<Self>) {
        if self
            .playback
            .read(cx)
            .now()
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
        let shape = self
            .skin
            .as_ref()
            .map(|s| s.shape.clone())
            .unwrap_or_default();
        let size = window.bounds().size;
        if (shape.clone(), size) != self.shape_applied
            && (shape != crate::skin::Shape::Rect
                || self.shape_applied.0 != crate::skin::Shape::Rect)
        {
            if let Some(skin) = &self.skin {
                platform::set_shape(window, &shape, skin.width, skin.height);
            } else {
                platform::set_shape(window, &shape, 1.0, 1.0);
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
        let glow = if self.is_tiny() {
            Vec::new()
        } else {
            let strength = crate::library_window::glow::strength(
                crate::settings::settings(cx).read(cx).value.cover_glow,
                theme.dark,
            );
            let now = crate::library_window::glow::playing(&self.playback, cx);
            self.glow_fade.layers(now, strength, window)
        };
        let radius = if self.style == MiniStyle::Strip {
            12.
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
            // Rounded corners only where the window can be transparent (macOS); elsewhere they
            // would leave dark corners.
            .when(cfg!(target_os = "macos"), |root| root.rounded(u(radius)))
            .bg(match self.style {
                MiniStyle::Strip => theme.surface,
                MiniStyle::Square => theme.ground,
            })
            .text_color(theme.text)
            .font_family(crate::theme::ui_font(cx))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.set_hovered(*hovered, cx)))
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                let delta = event.delta;
                this.playback.update(cx, |p, cx| p.wheel_volume(delta, cx));
                save_volume(cx);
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
    fn cover(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        match self.playback.read(cx).now().and_then(|n| n.cover.clone()) {
            Some(cover) => img(cover)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .size_full()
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
        match self.playback.read(cx).now() {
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
        let paused = self.playback.read(cx).is_paused();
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
    }

    /// The volume slider of the design: a 4-point track with a round knob.
    fn volume_slider(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let volume = if playback.is_muted() {
            0.0
        } else {
            playback.volume()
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
        let muted = self.playback.read(cx).is_muted();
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
        let total = playback.now().and_then(|n| n.duration);
        let position = match (self.drag, total) {
            (Drag::Seek(at), Some(total)) => total.mul_f32(at),
            _ => playback.position(),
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
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The approved layout (20/11), in design points on a 480 × 72 strip: two lines run
        // across the middle and the right — title and controls, then progress and volume.
        let (title, artist) = self.titles(cx);
        let playback = self.playback.read(cx);
        let paused = playback.is_paused();
        let volume = if playback.is_muted() {
            0.0
        } else {
            playback.volume()
        };
        let progress = match self.drag {
            Drag::Seek(at) => at,
            _ => self.progress(cx),
        };
        let hovered = self.hovered;
        let cover_group = SharedString::from("strip-cover");
        let at = |left: f32, top: f32| div().absolute().left(u(left)).top(u(top));

        // The title scrolls when it does not fit: a pause, a slow glide to the end, a pause.
        let line = format!("{title} · {artist}");
        let font_size = px(13.0 * self.scale);
        let ui = gpui::font(crate::theme::text_font());
        let runs = [
            gpui::TextRun {
                len: title.len(),
                font: gpui::Font {
                    weight: FontWeight::SEMIBOLD,
                    ..ui.clone()
                },
                color: theme.text.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            },
            gpui::TextRun {
                len: line.len() - title.len(),
                font: ui,
                color: theme.muted.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            },
        ];
        let text_width = f32::from(
            window
                .text_system()
                .shape_line(line.clone().into(), font_size, &runs, None)
                .width,
        );
        let room = 226.0 * self.scale;
        let total = playback.now().and_then(|n| n.duration);
        let gone = match (self.drag, total) {
            (Drag::Seek(at), Some(total)) => total.mul_f32(at),
            _ => playback.position(),
        };
        let time_label: SharedString = match (self.remaining, total) {
            (true, Some(total)) => format!("−{}", format_time(total.saturating_sub(gone))).into(),
            _ => format_time(gone).into(),
        };
        let overflow = (text_width - room).max(0.0);
        let line_text = || {
            div()
                .flex()
                .flex_none()
                .whitespace_nowrap()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                .child(
                    div()
                        .text_color(theme.muted)
                        .child(SharedString::from(format!(" · {artist}"))),
                )
        };
        // A title too long for its room glides like a ticker: a pause, then it slides left at a
        // steady pace and comes round again (the line is drawn twice, a gap apart), ending
        // where it started — no jumps, no going back. Once when the track starts, and over and
        // over while the mouse is on the strip.
        let title_view = if overflow > 0.5 {
            let gap = 40.0 * self.scale;
            let cycle = text_width + gap;
            let pause = 1.5;
            let glide = cycle / (30.0 * self.scale);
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
                .child(line_text())
                .child(div().flex_none().w(px(gap)))
                .child(line_text())
                .with_animation(
                    SharedString::from(format!("marquee-{line}-{}", self.hover_epoch)),
                    animation,
                    move |el, t| {
                        let moved = ((t - start) / (1.0 - start)).clamp(0.0, 1.0);
                        el.left(px(-cycle * moved))
                    },
                )
                .into_any_element()
        } else {
            line_text().into_any_element()
        };

        let this = cx.entity().downgrade();
        let seek = slider(
            "progress",
            matches!(self.drag, Drag::Seek(_)),
            div().h(u(16.)).flex().items_center().child(
                div()
                    .w_full()
                    .h(u(4.))
                    .rounded(u(2.))
                    .bg(theme.track)
                    .relative()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(progress))
                            .rounded(u(2.))
                            .bg(theme.accent),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(u(-3.))
                            .left(gpui::relative(progress))
                            .ml(u(-5.))
                            .size(u(10.))
                            .rounded_full()
                            .bg(theme.accent),
                    ),
            ),
            move |event, _, cx| {
                let _ = this.update(cx, |this, cx| this.slide_seek(event, cx));
            },
        );
        let this = cx.entity().downgrade();
        let volume_slider = slider(
            "volume",
            self.drag == Drag::Volume,
            div().h(u(14.)).flex().items_center().child(
                div()
                    .w_full()
                    .h(u(3.))
                    .rounded(u(2.))
                    .bg(theme.track)
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(volume))
                            .rounded(u(2.))
                            .bg(theme.text),
                    ),
            ),
            move |event, _, cx| {
                let _ = this.update(cx, |this, cx| this.slide_volume(event, cx));
            },
        );

        // Over the title: a dimmed "LumiFi" at rest; under the mouse, the way to the library,
        // the settings, the equalizer and the docked queue.
        let queue_open = self.settings.read(cx).value.strip_queue;
        let dock_above = self.dock == Dock::Bottom;
        let shuffle_color = if playback.is_shuffled() {
            theme.accent
        } else {
            theme.muted
        };
        let (repeat_icon, repeat_color) = match playback.repeat() {
            Repeat::Off => ("repeat", theme.muted),
            Repeat::All => ("repeat", theme.accent),
            Repeat::One => ("repeat-one", theme.accent),
        };
        let corner = |id: &'static str, name: &'static str, lit: bool| {
            div()
                .id(id)
                .size(u(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(u(4.))
                .cursor_pointer()
                .when(!lit, |d| d.opacity(0.55))
                .hover(|d| d.opacity(1.).bg(theme.hover))
                .child(icon(name, 11., if lit { theme.accent } else { theme.text }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let corners = div()
            .flex()
            .gap(u(2.))
            .child(
                corner("strip-library", "expand", false)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleLibrary), cx)),
            )
            .child(
                corner("strip-settings", "settings", false)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
            )
            .child(
                corner("strip-eq", "eq", crate::windows::equalizer_is_open(cx))
                    .on_click(|_, _, cx| cx.defer(crate::windows::toggle_equalizer)),
            );
        let small =
            |id: &'static str, name: &'static str, color: Rgba, action: Box<dyn gpui::Action>| {
                div()
                    .id(id)
                    .w(u(18.))
                    .h(u(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon(name, 12., color))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
            };

        div()
            .absolute()
            .inset_0()
            .when(cfg!(target_os = "macos"), |d| {
                d.border_1().border_color(theme.hairline).rounded(u(12.))
            })
            // The cover: under the mouse it darkens and shows the way back to the library; drag
            // it to move the strip.
            .child(
                self.cover_press(
                    at(0., 0.)
                        .id("strip-cover")
                        .group(cover_group.clone())
                        .size(u(72.))
                        .overflow_hidden()
                        .child(self.cover(theme, cx))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(gpui::rgba(0x00000080))
                                .opacity(0.)
                                .group_hover(cover_group, |s| s.opacity(1.))
                                .child(icon("expand", 20., gpui::rgb(0xffffff))),
                        ),
                    cx,
                ),
            )
            .child(if hovered {
                at(84., 2.).child(corners).into_any_element()
            } else {
                at(88., 5.)
                    .text_size(u(10.))
                    .line_height(u(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.faint)
                    .opacity(0.7)
                    .child(crate::i18n::t("LumiFi"))
                    .into_any_element()
            })
            .child(
                at(88., 22.)
                    .w(u(226.))
                    .h(u(18.))
                    .overflow_hidden()
                    .text_size(u(13.))
                    .line_height(u(18.))
                    .child(title_view),
            )
            .child(at(88., 44.).w(u(176.)).child(seek))
            // The time, small beside the bar; a click swaps time gone and time left.
            .child(
                at(270., 44.)
                    .id("strip-time")
                    .w(u(40.))
                    .h(u(16.))
                    .flex()
                    .items_center()
                    .text_size(u(10.5))
                    .text_color(theme.muted)
                    .cursor_pointer()
                    .child(time_label)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                        this.remaining = !this.remaining;
                        cx.notify();
                    })),
            )
            .child(
                at(330., 15.)
                    .w(u(136.))
                    .h(u(26.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(small(
                        "shuffle",
                        "shuffle",
                        shuffle_color,
                        Box::new(ToggleShuffle),
                    ))
                    .child(button(
                        "previous",
                        22.,
                        26.,
                        icon("previous", 15., theme.text),
                        Previous,
                    ))
                    .child(
                        button(
                            "play",
                            26.,
                            26.,
                            icon(if paused { "play" } else { "pause" }, 13., theme.on_accent),
                            TogglePlay,
                        )
                        .rounded_full()
                        .bg(theme.accent),
                    )
                    .child(button(
                        "next",
                        22.,
                        26.,
                        icon("next", 15., theme.text),
                        Next,
                    ))
                    .child(small(
                        "repeat",
                        repeat_icon,
                        repeat_color,
                        Box::new(CycleRepeat),
                    )),
            )
            .child(at(358., 45.).w(u(80.)).child(volume_slider))
            // Quits LumiFi: small and discreet in the top-right corner.
            .child(
                at(462., 3.)
                    .id("strip-quit")
                    .size(u(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(u(3.))
                    .cursor_pointer()
                    .opacity(0.45)
                    .hover(|d| d.opacity(1.).bg(theme.hover))
                    .child(icon("close", 8., theme.text))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(Quit), cx)),
            )
            // The docked queue: a small triangle in the corner opens it, pointing where it will
            // appear; the queue itself has the one that closes it.
            .when(!queue_open, |d| {
                d.child(
                    at(460., 52.)
                        .id("strip-queue-open")
                        .size(u(16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(u(4.))
                        .cursor_pointer()
                        .opacity(0.6)
                        .hover(|d| d.opacity(1.).bg(theme.hover))
                        .child(icon(
                            if dock_above {
                                "triangle-up"
                            } else {
                                "triangle-down"
                            },
                            8.,
                            theme.text,
                        ))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                            this.settings
                                .update(cx, |s, cx| s.update(cx, |v| v.strip_queue = true));
                        })),
                )
            })
            .into_any_element()
    }

    // The smallest square (50%): only the cover; controls in a small bar under the mouse ------

    fn is_tiny(&self) -> bool {
        self.skin.is_none() && self.style == MiniStyle::Square && self.scale < 0.6
    }

    fn render_tiny(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let paused = self.playback.read(cx).is_paused();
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
                        .child(self.cover(theme, cx)),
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
        let subtitle = match playback.now() {
            Some(now) => now.subtitle.clone(),
            None => artist,
        };
        let shuffle = if playback.is_shuffled() {
            theme.accent
        } else {
            theme.muted
        };
        let (repeat_icon, repeat_color) = match playback.repeat() {
            Repeat::Off => ("repeat", theme.muted),
            Repeat::All => ("repeat", theme.accent),
            Repeat::One => ("repeat-one", theme.accent),
        };
        let volume = if playback.is_muted() {
            0
        } else {
            (playback.volume() * 100.0).round() as u32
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
                        .child(self.cover(theme, cx)),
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
