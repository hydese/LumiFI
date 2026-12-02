//! The queue docked to the strip ("Pila" in the design): a second small window 6 points under
//! the strip (above it when the strip sits at the bottom of the screen). The strip's queue
//! button shows and hides it; it follows the strip when the strip moves.

use std::time::Duration;

use gpui::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Rems, Render,
    SharedString, StatefulInteractiveElement, Styled, UniformListScrollHandle, Window, div,
    prelude::*, rems, uniform_list,
};

use crate::library::{Library, library};
use crate::library_window::parts::{cover, label};
use crate::playback::{Playback, playback};
use crate::queue_drag::QueueDrag;
use crate::settings::settings;
use crate::theme::Theme;
use crate::widgets::icon;

/// The queue window's height in design points at 100% (it is as wide as the strip), and its
/// distance from the strip.
pub const HEIGHT: f32 = 268.0;
pub const GAP: f32 = 6.0;
const ROW: f32 = 44.0;

fn u(points: f32) -> Rems {
    rems(points / 16.0)
}

pub struct StripQueue {
    /// The queue sits above the strip (the strip is docked at the bottom of the screen).
    above: bool,
    playback: Entity<Playback>,
    library: Entity<Library>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<gpui::Subscription>,
}

impl StripQueue {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let playback = playback(cx);
        let library = library(cx);
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe(&playback, |_, _, cx| cx.notify()),
            cx.observe(&library, |_, _, cx| cx.notify()),
            cx.observe(&settings(cx), |this, settings, cx| {
                this.above = settings.read(cx).value.mini_dock == crate::settings::Dock::Bottom;
                cx.notify()
            }),
        ];
        let above = settings(cx).read(cx).value.mini_dock == crate::settings::Dock::Bottom;
        Self {
            above,
            playback,
            library,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }
}

/// "12 brani · 48 min"
fn summary(count: usize, total: Duration) -> String {
    let brani = crate::i18n::t(if count == 1 { "brano" } else { "brani" });
    let minutes = (total.as_secs() + 30) / 60;
    if minutes >= 60 {
        format!("{count} {brani} · {} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{count} {brani} · {minutes} min")
    }
}

impl Render for StripQueue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = settings(cx).read(cx).value.mini_scale;
        window.set_rem_size(gpui::px(16.0 * scale));
        let theme = Theme::current(window, cx);
        let (queue, at) = self.playback.read(cx).upcoming();
        let playing = !self.playback.read(cx).is_paused();
        let data = self.library.read(cx).data();
        // From the playing track on: what is still to come.
        let rest: Vec<_> = queue.iter().skip(at).cloned().collect();
        let total = rest
            .iter()
            .filter_map(|p| data.by_path.get(p).and_then(|&i| data.tracks[i].duration))
            .sum::<Duration>();
        let count = rest.len();
        let this = cx.entity().downgrade();
        let accent = theme.accent;
        let list = uniform_list("strip-queue", count, move |range, _, _| {
            range
                .map(|row| {
                    let position = at + row;
                    let info = label(&data, &rest[row]);
                    let current = row == 0;
                    let jump = this.clone();
                    let drop_on = this.clone();
                    let title: SharedString = info.title.clone();
                    div()
                        .id(("strip-queue-row", position))
                        .w_full()
                        .h(u(ROW))
                        .px(u(8.))
                        .flex()
                        .items_center()
                        .gap(u(10.))
                        .rounded(u(6.))
                        .cursor_pointer()
                        .when(current, |d| d.bg(theme.accent_soft))
                        .when(!current, |d| d.hover(|d| d.bg(theme.hover)))
                        .child(
                            div()
                                .w(u(12.))
                                .flex()
                                .justify_center()
                                .when(!current, |d| d.child(icon("grip", 12., theme.faint))),
                        )
                        .child(cover(info.cover.as_deref(), Some(30.0 * scale), 4., &theme))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(u(12.5))
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .when(current, |d| d.text_color(theme.accent_text))
                                        .child(info.title),
                                )
                                .child(
                                    div()
                                        .text_size(u(11.))
                                        .text_color(theme.muted)
                                        .truncate()
                                        .child(info.artist),
                                ),
                        )
                        .child(if current {
                            icon(if playing { "waves" } else { "pause" }, 18., theme.accent)
                                .into_any_element()
                        } else {
                            div()
                                .text_size(u(11.))
                                .text_color(theme.faint)
                                .children(info.duration)
                                .into_any_element()
                        })
                        .when(!current, |d| {
                            d.on_drag(QueueDrag { position, title }, |drag, _, _, cx| {
                                cx.new(|_| drag.clone())
                            })
                        })
                        .drag_over::<QueueDrag>(move |style, _, _, _| {
                            style.border_t_2().border_color(accent)
                        })
                        .on_drop(move |drag: &QueueDrag, _, cx| {
                            let from = drag.position;
                            // The playing track stays first: dropping on it puts the track next.
                            let to = position.max(at + 1);
                            let _ = drop_on.update(cx, |this, cx| {
                                this.playback
                                    .update(cx, |p, cx| p.drop_in_queue(from, to, cx))
                            });
                        })
                        .on_click(move |_, _, cx| {
                            let _ = jump.update(cx, |this, cx| {
                                this.playback.update(cx, |p, cx| {
                                    if current {
                                        p.toggle_play(cx)
                                    } else {
                                        p.play_queue_position(position, cx)
                                    }
                                })
                            });
                        })
                })
                .collect()
        })
        .track_scroll(self.scroll.clone())
        .size_full();

        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(cfg!(target_os = "macos"), |d| {
                d.rounded(u(12.)).border_1().border_color(theme.hairline)
            })
            .bg(theme.surface)
            .text_color(theme.text)
            .font_family(crate::theme::ui_font(cx))
            .child(
                div()
                    .id("strip-queue-header")
                    .h(u(40.))
                    .flex_none()
                    .pl(u(14.))
                    .pr(u(8.))
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .child(
                        div()
                            .text_size(u(13.))
                            .font_weight(FontWeight::BOLD)
                            .child(crate::i18n::t("Coda")),
                    )
                    .child(
                        div()
                            .text_size(u(11.5))
                            .text_color(theme.muted)
                            .child(summary(count, total)),
                    )
                    .when(count > 1, |d| {
                        d.child(div().text_size(u(11.5)).text_color(theme.faint).child("·"))
                            .child(
                                div()
                                    .id("strip-queue-clear")
                                    .text_size(u(11.5))
                                    .text_color(theme.muted)
                                    .cursor_pointer()
                                    .hover(|d| d.text_color(theme.accent_text))
                                    .child(crate::i18n::t("Svuota"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.playback.update(cx, |p, cx| p.clear_upcoming(cx))
                                    })),
                            )
                    })
                    .child(div().flex_1())
                    // The triangle that closes the queue, pointing back at the strip.
                    .child(
                        div()
                            .id("strip-queue-close")
                            .size(u(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(u(6.))
                            .cursor_pointer()
                            .opacity(0.7)
                            .hover(|d| d.opacity(1.).bg(theme.hover))
                            .child(icon(
                                if self.above {
                                    "triangle-down"
                                } else {
                                    "triangle-up"
                                },
                                9.,
                                theme.text,
                            ))
                            .on_click(|_, _, cx| {
                                let settings = settings(cx);
                                settings
                                    .update(cx, |s, cx| s.update(cx, |v| v.strip_queue = false));
                            }),
                    ),
            )
            .child(div().h_px().flex_none().bg(theme.hairline))
            .when(count == 0, |d| {
                d.child(
                    div()
                        .p(u(14.))
                        .text_size(u(12.))
                        .text_color(theme.muted)
                        .child(crate::i18n::t("La coda è vuota.")),
                )
            })
            .when(count > 0, |d| {
                d.child(
                    div()
                        .pt(u(4.))
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(list),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_reads_well() {
        assert_eq!(summary(1, Duration::from_secs(200)), "1 brano · 3 min");
        assert_eq!(
            summary(12, Duration::from_secs(4380)),
            "12 brani · 1 h 13 min"
        );
    }
}
