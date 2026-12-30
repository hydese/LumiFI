//! The queue docked to the strip: a second small window just under the strip (above it when the
//! strip sits at the bottom of the screen), in the style of the library's queue: a rounded card
//! of its own with the cover's colour behind; what comes next, and under it what played before. The triangle under the strip's repeat button opens it, its own triangle closes it; it
//! follows the strip when the strip moves.

use gpui::{
    ClickEvent, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Rems,
    Render, StatefulInteractiveElement, Styled, UniformListScrollHandle, Window, div, prelude::*,
    rems,
};

use crate::library::{Library, library};
use crate::library_window::queue_list::{QueueList, head_button, head_title};
use crate::playback::{Playback, playback};
use crate::settings::settings;
use crate::theme::Theme;
use crate::widgets::icon;

/// The queue window's height in design points at 100% (it is as wide as the strip), and its
/// distance from the strip.
pub const HEIGHT: f32 = 316.0;
pub const GAP: f32 = 8.0;
const RADIUS: f32 = crate::mini_player::STRIP_RADIUS;

fn u(points: f32) -> Rems {
    rems(points / 16.0)
}

pub struct StripQueue {
    /// The queue sits above the strip (the strip is docked at the bottom of the screen).
    above: bool,
    playback: Entity<Playback>,
    library: Entity<Library>,
    scroll: UniformListScrollHandle,
    /// The cover's colour behind, dissolving between songs as in the library.
    glow: crate::library_window::glow::Fade,
    /// Keys work here as on the strip (Q closes the queue, space plays...): on Windows the queue
    /// window can become the active one when it opens or is clicked.
    focus: gpui::FocusHandle,
    _subscriptions: Vec<gpui::Subscription>,
}

impl StripQueue {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::platform::no_system_frame(window);
        let playback = playback(cx);
        let library = library(cx);
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            // Dragged by its header: the strip comes along.
            cx.observe_window_bounds(window, |_, window, cx| {
                let queue = crate::platform::frame(window);
                cx.defer(move |cx| crate::windows::strip_follows_queue(queue, cx));
            }),
            cx.observe(&playback, |_, _, cx| cx.notify()),
            cx.observe(&library, |_, _, cx| cx.notify()),
            cx.observe(&settings(cx), |this, settings, cx| {
                this.above = settings.read(cx).value.mini_dock == crate::settings::Dock::Bottom;
                cx.notify()
            }),
        ];
        let above = settings(cx).read(cx).value.mini_dock == crate::settings::Dock::Bottom;
        let focus = cx.focus_handle();
        window.focus(&focus);
        Self {
            above,
            playback,
            library,
            scroll: UniformListScrollHandle::new(),
            glow: Default::default(),
            focus,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for StripQueue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = settings(cx).read(cx).value.mini_scale;
        window.set_rem_size(gpui::px(16.0 * scale));
        let theme = Theme::current(window, cx);
        let strength = crate::library_window::glow::strength(
            settings(cx).read(cx).value.glow_level(),
            theme.dark,
        );
        let now = crate::library_window::glow::playing(&self.playback, cx);
        self.glow.radius = RADIUS * scale;
        let glow = self.glow.layers(now, strength, window);

        let list = QueueList::read(self.library.read(cx).data(), &self.playback, cx);
        let (has_next, has_history) = (list.has_next(), list.has_history());
        let head = head_title(&list, 16., &theme);
        let body = list.render("strip-queue", self.scroll.clone(), None, &theme);
        let close = div()
            .id("strip-queue-close")
            .size(u(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .opacity(0.7)
            .hover(|d| d.opacity(1.).bg(theme.hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // A triangle pointing back at the strip: the queue goes back into it.
            .child(icon(
                if self.above {
                    "triangle-down"
                } else {
                    "triangle-up"
                },
                8.,
                theme.text,
            ))
            .on_click(|_, _, cx| {
                let settings = settings(cx);
                settings.update(cx, |s, cx| s.update(cx, |v| v.strip_queue = false));
            });

        div()
            .key_context(crate::actions::PLAYER_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(u(RADIUS))
            .border_1()
            .border_color(theme.hairline)
            .bg(theme.surface)
            .text_color(theme.text)
            .font_family(crate::theme::ui_font(cx))
            .children(glow)
            .child(
                div()
                    .h(u(60.))
                    .flex_none()
                    .pl(u(18.))
                    .pr(u(12.))
                    .gap(u(2.))
                    .flex()
                    .items_center()
                    // The header moves the queue, and the strip with it.
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        crate::platform::start_drag(window)
                    })
                    .child(head)
                    .when(has_next, |d| {
                        d.child(
                            head_button("strip-queue-clear", "trash", 15., &theme).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.playback.update(cx, |p, cx| p.clear_upcoming(cx))
                                }),
                            ),
                        )
                    })
                    .when(has_history, |d| {
                        d.child(
                            head_button("strip-queue-history", "clock", 16., &theme).on_click(
                                cx.listener(|this, _: &ClickEvent, window, cx| {
                                    let data = this.library.read(cx).data();
                                    QueueList::read(data, &this.playback, cx)
                                        .jump(&this.scroll, window);
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .child(close),
            )
            .child(body)
    }
}
