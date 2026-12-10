//! The queue docked to the strip: a second small window just under the strip (above it when the
//! strip sits at the bottom of the screen), in the style of the library's queue: a rounded card
//! of its own with the cover's colour behind, "Coda" and "Cronologia" tabs and round 56-point
//! rows. The triangle under the strip's repeat button opens it, its own triangle closes it; it
//! follows the strip when the strip moves.

use std::time::Duration;

use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Rems, Render, SharedString, StatefulInteractiveElement, Styled,
    UniformListScrollHandle, Window, div, prelude::*, rems, uniform_list,
};

use crate::library::{Library, LibraryData, library};
use crate::library_window::parts::{HOVERED_TEXT, cover_with_action, label};
use crate::playback::{Playback, playback};
use crate::queue_drag::QueueDrag;
use crate::settings::settings;
use crate::theme::Theme;
use crate::widgets::icon;

/// The queue window's height in design points at 100% (it is as wide as the strip), and its
/// distance from the strip.
pub const HEIGHT: f32 = 316.0;
pub const GAP: f32 = 8.0;
const ROW: f32 = 56.0;
const RADIUS: f32 = 24.0;

fn u(points: f32) -> Rems {
    rems(points / 16.0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Next,
    History,
}

pub struct StripQueue {
    /// The queue sits above the strip (the strip is docked at the bottom of the screen).
    above: bool,
    tab: Tab,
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
            tab: Tab::Next,
            playback,
            library,
            scroll: UniformListScrollHandle::new(),
            glow: Default::default(),
            focus,
            _subscriptions: subscriptions,
        }
    }
}

/// How long a track lasts, local or Spotify.
fn duration_of(data: &LibraryData, path: &std::path::Path) -> Option<Duration> {
    if let Some(d) = crate::spotify::describe(path) {
        return d.duration;
    }
    data.by_path
        .get(path)
        .and_then(|&i| data.tracks[i].duration)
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
        // Light over a white or pale grey cover, as the strip is.
        let light = crate::library_window::glow::light_now(&self.playback, cx);
        let theme = Theme::current(window, cx).for_player(light, cx);
        let strength = crate::library_window::glow::strength_now(
            settings(cx).read(cx).value.cover_glow,
            theme.dark,
            &self.playback,
            cx,
        );
        let now = crate::library_window::glow::playing(&self.playback, cx);
        self.glow.radius = RADIUS * scale;
        let glow = self.glow.layers(now, strength, window);

        let body = match self.tab {
            Tab::Next => self.render_next(&theme, scale, cx),
            Tab::History => self.render_history(&theme, scale, cx),
        };

        // The tabs, as in the library's queue.
        let tabs = div()
            .p(u(3.))
            .flex()
            .gap(u(2.))
            .rounded(u(12.))
            .bg(theme.hover)
            .children(
                [
                    (Tab::Next, crate::i18n::t("Coda")),
                    (Tab::History, crate::i18n::t("Cronologia")),
                ]
                .map(|(tab, text)| {
                    let on = self.tab == tab;
                    div()
                        .id(text)
                        .h(u(26.))
                        .px(u(12.))
                        .flex()
                        .items_center()
                        .rounded(u(9.))
                        .cursor_pointer()
                        .text_size(u(12.5))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .when(on, |d| {
                            d.bg(theme.raised)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                        })
                        .when(!on, |d| {
                            d.text_color(theme.muted)
                                .hover(|d| d.text_color(theme.text))
                        })
                        .child(text)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.tab = tab;
                            cx.notify();
                        }))
                }),
            );
        let close = div()
            .id("strip-queue-close")
            .size(u(28.))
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
                    .h(u(52.))
                    .flex_none()
                    .pl(u(12.))
                    .pr(u(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    // The header moves the queue, and the strip with it.
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        crate::platform::start_drag(window)
                    })
                    .child(tabs)
                    .child(close),
            )
            .child(body)
    }
}

impl StripQueue {
    /// "Coda": the track playing and what comes after it. Click to jump, drag to move, × to
    /// remove.
    fn render_next(&self, theme: &Theme, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = *theme;
        let (queue, at) = self.playback.read(cx).upcoming();
        let playing = !self.playback.read(cx).shown_paused();
        let data = self.library.read(cx).data();
        // From the playing track on: what is still to come.
        let rest: Vec<_> = queue.iter().skip(at).cloned().collect();
        let total = rest
            .iter()
            .filter_map(|p| duration_of(&data, p))
            .sum::<Duration>();
        let count = rest.len();
        if count == 0 {
            return div()
                .px(u(18.))
                .pt(u(4.))
                .text_size(u(12.5))
                .text_color(theme.muted)
                .child(crate::i18n::t("La coda è vuota."))
                .into_any_element();
        }
        let this = cx.entity().downgrade();
        let accent = theme.accent;
        let list = uniform_list("strip-queue", count, move |range, _, _| {
            range
                .map(|row| {
                    let position = at + row;
                    let info = label(&data, &rest[row]);
                    let current = row == 0;
                    let group = SharedString::from(format!("strip-queue-{position}"));
                    let jump = this.clone();
                    let drop_on = this.clone();
                    let remove = this.clone();
                    let title: SharedString = info.title.clone();
                    div()
                        .id(("strip-queue-row", position))
                        .group(group.clone())
                        .w_full()
                        .h(u(ROW))
                        .px(u(8.))
                        .flex()
                        .items_center()
                        .gap(u(12.))
                        .rounded(u(14.))
                        .cursor_pointer()
                        .when(current, |d| d.bg(theme.accent_soft))
                        .when(!current, |d| d.hover(|d| d.bg(theme.hover)))
                        .child(cover_with_action(
                            info.cover.as_deref(),
                            40. * scale,
                            10. * scale,
                            if current && playing { "pause" } else { "play" },
                            &group,
                            &theme,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .group_hover(group.clone(), |s| s.opacity(HOVERED_TEXT))
                                .flex()
                                .flex_col()
                                .gap(u(2.))
                                .child(
                                    div()
                                        .text_size(u(13.5))
                                        .truncate()
                                        .when(current, |d| {
                                            d.text_color(theme.accent_text)
                                                .font_weight(FontWeight::SEMIBOLD)
                                        })
                                        .child(info.title),
                                )
                                .child(
                                    div()
                                        .text_size(u(12.))
                                        .text_color(theme.muted)
                                        .truncate()
                                        .child(info.artist),
                                ),
                        )
                        .child(if current {
                            div()
                                .flex_none()
                                .pr(u(6.))
                                .child(icon(if playing { "waves" } else { "pause" }, 20., accent))
                                .into_any_element()
                        } else {
                            // The length; under the mouse, × in its place.
                            div()
                                .flex_none()
                                .relative()
                                .w(u(36.))
                                .h(u(28.))
                                .flex()
                                .items_center()
                                .justify_end()
                                .child(
                                    div()
                                        .pr(u(6.))
                                        .text_size(u(11.5))
                                        .text_color(theme.faint)
                                        .group_hover(group.clone(), |s| s.opacity(0.))
                                        .children(info.duration),
                                )
                                .child(
                                    div()
                                        .id(("strip-queue-remove", position))
                                        .absolute()
                                        .right_0()
                                        .top_0()
                                        .size(u(28.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded_full()
                                        .opacity(0.)
                                        .group_hover(group, |s| s.opacity(1.))
                                        .hover(|d| d.bg(theme.hover))
                                        .child(icon("close", 12., theme.muted))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            let _ = remove.update(cx, |this, cx| {
                                                this.playback.update(cx, |p, cx| {
                                                    p.remove_from_queue(position, cx)
                                                })
                                            });
                                        }),
                                )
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
        .flex_1()
        .w_full()
        .px(u(8.))
        .pb(u(8.));

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                // "14 brani · 52 min · Svuota"; it moves the window like the header.
                div()
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        crate::platform::start_drag(window)
                    })
                    .px(u(18.))
                    .pb(u(6.))
                    .flex()
                    .items_center()
                    .gap(u(6.))
                    .text_size(u(11.5))
                    .text_color(theme.faint)
                    .child(summary(count, total))
                    .when(count > 1, |d| {
                        d.child("·").child(
                            div()
                                .id("strip-queue-clear")
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .text_color(theme.muted)
                                .cursor_pointer()
                                .hover(|d| d.text_color(theme.text))
                                .child(crate::i18n::t("Svuota"))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.playback.update(cx, |p, cx| p.clear_upcoming(cx))
                                })),
                        )
                    }),
            )
            .child(list)
            .into_any_element()
    }

    /// "Cronologia": what played, newest first. A click plays it again, right now.
    fn render_history(&self, theme: &Theme, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = *theme;
        let played = crate::history::list();
        if played.is_empty() {
            return div()
                .px(u(18.))
                .pt(u(4.))
                .text_size(u(12.5))
                .text_color(theme.muted)
                .child(crate::i18n::t("Qui compaiono i brani che ascolti."))
                .into_any_element();
        }
        let data = self.library.read(cx).data();
        let this = cx.entity().downgrade();
        uniform_list("strip-history", played.len(), move |range, _, _| {
            range
                .map(|row| {
                    let item = &played[row];
                    let info = label(&data, &item.path);
                    let group = SharedString::from(format!("strip-history-{row}"));
                    let path = item.path.clone();
                    let replay = this.clone();
                    div()
                        .id(("strip-history-row", row))
                        .group(group.clone())
                        .w_full()
                        .h(u(ROW))
                        .px(u(8.))
                        .flex()
                        .items_center()
                        .gap(u(12.))
                        .rounded(u(14.))
                        .cursor_pointer()
                        .hover(|d| d.bg(theme.hover))
                        .child(cover_with_action(
                            info.cover.as_deref(),
                            40. * scale,
                            10. * scale,
                            "play",
                            &group,
                            &theme,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .group_hover(group.clone(), |s| s.opacity(HOVERED_TEXT))
                                .flex()
                                .flex_col()
                                .gap(u(2.))
                                .child(div().text_size(u(13.5)).truncate().child(info.title))
                                .child(
                                    div()
                                        .text_size(u(12.))
                                        .text_color(theme.muted)
                                        .truncate()
                                        .child(info.artist),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .pr(u(6.))
                                .text_size(u(11.5))
                                .text_color(theme.faint)
                                .child(crate::history::ago(item.at)),
                        )
                        .on_click(move |_, _, cx| {
                            let path = path.clone();
                            let _ = replay.update(cx, |this, cx| {
                                this.playback.update(cx, |p, cx| {
                                    p.play_next(vec![path], cx);
                                    p.next(cx);
                                })
                            });
                        })
                })
                .collect()
        })
        .flex_1()
        .w_full()
        .px(u(8.))
        .pb(u(8.))
        .into_any_element()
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
