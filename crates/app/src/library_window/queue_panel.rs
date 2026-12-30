//! The queue, on the right of the library: what is playing, what comes next and, further down,
//! what played before.

use crate::zoom::px;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, div, prelude::*,
};

use super::LibraryWindow;
use super::parts::{cover_with_action, plain_bar};
use super::queue_list::{Menu, QueueList, head_button, head_title};
use crate::theme::Theme;
use crate::widgets::OneLine as _;
use crate::widgets::icon;

impl LibraryWindow {
    pub(super) fn render_queue(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let list = QueueList::read(self.library.read(cx).data(), &self.playback, cx);
        let theme = *theme;
        let this = cx.entity().downgrade();
        let menu: Menu = std::rc::Rc::new(move |path, position, cx| {
            let _ = this.update(cx, |this, cx| {
                this.track_menu(vec![path], position, None, cx)
            });
        });
        let now = list
            .now
            .clone()
            .map(|path| self.now_card(&list, &path, menu.clone(), &theme, cx));
        div()
            .w(px(self.queue_width(cx)))
            .h_full()
            .flex_none()
            .relative()
            .flex()
            .flex_col()
            .mr(px(14.))
            .mt(px(2.))
            .rounded(px(24.))
            .overflow_hidden()
            .border_1()
            .border_color(theme.hairline)
            // The colour behind the library comes through.
            .bg(gpui::Rgba {
                a: if theme.dark { 0.6 } else { 0.72 },
                ..theme.raised
            })
            // The left edge: drag it to make the queue wider or narrower.
            .child(
                div()
                    .id("queue-resize")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-3.))
                    .w(px(6.))
                    .cursor_col_resize()
                    .hover(|d| d.bg(theme.hairline_strong))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                            this.resizing_queue = true;
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .pl(px(18.))
                    .pr(px(12.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(head_title(&list, 19., &theme))
                    .when(list.has_next(), |d| {
                        d.child(
                            head_button("queue-clear", "trash", 15., &theme)
                                .tooltip(|_, cx| {
                                    super::parts::tip(crate::i18n::t("Svuota la coda"), cx)
                                })
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.playback.update(cx, |p, cx| p.clear_upcoming(cx))
                                })),
                        )
                    })
                    .when(list.has_history(), |d| {
                        d.child(
                            head_button("queue-history", "clock", 16., &theme)
                                .tooltip(|_, cx| {
                                    super::parts::tip(crate::i18n::t("Ascoltati prima"), cx)
                                })
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    let data = this.library.read(cx).data();
                                    QueueList::read(data, &this.playback, cx)
                                        .jump(&this.queue_scroll, window);
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        head_button("queue-close", "close", 13., &theme).on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.queue_open = false;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .children(now)
            .child(list.render(
                "queue",
                super::autoscroll::shown_list(&self.queue_scroll),
                Some(menu),
                &theme,
            ))
            .into_any_element()
    }

    /// The track loaded, bigger than the others, with how far it is. A click plays or pauses.
    fn now_card(
        &self,
        list: &QueueList,
        path: &std::path::Path,
        menu: Menu,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let info = list.describe(path);
        let playback = self.playback.read(cx);
        let playing = !playback.shown_paused();
        let progress = playback.shown_progress();
        let group = SharedString::from("queue-now");
        let toggle = self.playback.clone();
        let path = path.to_path_buf();
        div()
            .flex_none()
            .px(px(12.))
            .pb(px(10.))
            .child(
                div()
                    .id("queue-now")
                    .group(group.clone())
                    .p(px(10.))
                    .rounded(px(16.))
                    .bg(theme.hover)
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(cover_with_action(
                                info.cover.as_deref(),
                                58.,
                                10.,
                                if playing { "pause" } else { "play" },
                                &group,
                                theme,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::BOLD)
                                            .one_line()
                                            .child(info.title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(theme.muted)
                                            .one_line()
                                            .child(info.artist),
                                    ),
                            )
                            .child(icon(
                                if playing { "waves" } else { "pause" },
                                if playing { 26. } else { 16. },
                                theme.accent_text,
                            )),
                    )
                    .child(plain_bar(progress, 3., theme))
                    .on_mouse_up(MouseButton::Right, move |event, _, cx| {
                        menu(path.clone(), event.position, cx)
                    })
                    .on_click(move |_, _, cx| toggle.update(cx, |p, cx| p.toggle_play(cx))),
            )
            .into_any_element()
    }
}
