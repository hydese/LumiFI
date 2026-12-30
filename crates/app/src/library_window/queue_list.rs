//! The queue as one list, for the library's panel and the strip's: what comes next, and under it
//! what played before. Click to play, drag to move, × to remove.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, ScrollStrategy, SharedString, StatefulInteractiveElement, Styled,
    UniformListScrollHandle, Window, div, prelude::*, uniform_list,
};

use super::parts::{HOVERED_TEXT, TrackLabel, cover_with_action, label};
use crate::history::Played;
use crate::library::LibraryData;
use crate::playback::Playback;
use crate::queue_drag::QueueDrag;
use crate::theme::Theme;
use crate::widgets::OneLine as _;
use crate::widgets::icon;
use crate::zoom::px;

pub(crate) const ROW: f32 = 56.0;
/// How much of a long queue is listed; the rest is counted.
const SHOWN_NEXT: usize = 50;

/// What a right click on a row does: the track and where the mouse is.
pub(crate) type Menu = Rc<dyn Fn(PathBuf, Point<Pixels>, &mut App)>;

/// How long a track lasts, local or Spotify.
fn duration_of(data: &LibraryData, path: &Path) -> Option<Duration> {
    if let Some(d) = crate::spotify::describe(path) {
        return d.duration;
    }
    data.by_path
        .get(path)
        .and_then(|&i| data.tracks[i].duration)
}

/// "12 brani · 48 min"
fn summary(count: usize, total: Duration) -> String {
    let songs = crate::i18n::t(if count == 1 { "brano" } else { "brani" });
    let minutes = (total.as_secs() + 30) / 60;
    if minutes >= 60 {
        format!("{count} {songs} · {} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{count} {songs} · {minutes} min")
    }
}

/// The queue now, ready to be drawn.
pub(crate) struct QueueList {
    data: Arc<LibraryData>,
    playback: Entity<Playback>,
    /// The track loaded, and what comes after it.
    pub now: Option<PathBuf>,
    next: Vec<PathBuf>,
    /// Where `next` starts in the queue.
    first: usize,
    /// What played, newest first, without the track loaded.
    played: Vec<Played>,
}

/// What a row of the list is.
enum Row {
    Next(usize),
    /// Nothing comes next.
    Nothing,
    /// This many more, not listed.
    More(usize),
    /// "Ascoltati prima"
    Title,
    Played(usize),
}

impl QueueList {
    pub fn read(data: Arc<LibraryData>, playback: &Entity<Playback>, cx: &App) -> Self {
        let (queue, at) = playback.read(cx).upcoming();
        let now = queue.get(at).cloned();
        let mut played = crate::history::list();
        if played.first().map(|p| &p.path) == now.as_ref() && now.is_some() {
            played.remove(0);
        }
        Self {
            data,
            playback: playback.clone(),
            first: at + 1,
            next: queue.into_iter().skip(at + 1).collect(),
            now,
            played,
        }
    }

    /// Something comes after the track loaded.
    pub fn has_next(&self) -> bool {
        !self.next.is_empty()
    }

    pub fn has_history(&self) -> bool {
        !self.played.is_empty()
    }

    /// "12 brani · 48 min", of what comes next.
    pub fn summary(&self) -> String {
        if self.now.is_none() {
            return crate::i18n::t("Nessun brano").to_owned();
        }
        if self.next.is_empty() {
            return crate::i18n::t("Niente dopo questo brano").to_owned();
        }
        let total = self
            .next
            .iter()
            .filter_map(|p| duration_of(&self.data, p))
            .sum();
        summary(self.next.len(), total)
    }

    pub fn describe(&self, path: &Path) -> TrackLabel {
        label(&self.data, path)
    }

    /// The rows before the title of what played.
    fn upper(&self) -> usize {
        self.next.len().min(SHOWN_NEXT) + usize::from(self.next.len() > SHOWN_NEXT)
            // An empty queue says so.
            + usize::from(self.next.is_empty() && self.now.is_none())
    }

    fn rows(&self) -> usize {
        let history = if self.played.is_empty() {
            0
        } else {
            1 + self.played.len()
        };
        self.upper() + history
    }

    fn row(&self, i: usize) -> Row {
        let upper = self.upper();
        if i > upper {
            Row::Played(i - upper - 1)
        } else if i == upper {
            Row::Title
        } else if self.next.is_empty() {
            Row::Nothing
        } else if i == SHOWN_NEXT {
            Row::More(self.next.len() - SHOWN_NEXT)
        } else {
            Row::Next(i)
        }
    }

    /// The clock of the header: down to what played, and back up to what comes next.
    pub fn jump(&self, scroll: &UniformListScrollHandle, window: &Window) {
        let base = scroll.0.borrow().base_handle.clone();
        let gone = -f32::from(base.offset().y);
        let title = self.upper() as f32 * ROW * crate::zoom::factor(window);
        if gone + 1.0 >= title.min(f32::from(base.max_offset().height)) && gone > 1.0 {
            scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        } else {
            scroll.scroll_to_item_strict(self.upper(), ScrollStrategy::Top);
        }
    }

    /// The list. `scroll` as it is to be tracked.
    pub fn render(
        self,
        id: &'static str,
        scroll: UniformListScrollHandle,
        menu: Option<Menu>,
        theme: &Theme,
    ) -> AnyElement {
        let theme = *theme;
        let count = self.rows();
        uniform_list(id, count, move |range, _, _| {
            range
                .map(|i| match self.row(i) {
                    Row::Next(n) => self.next_row(id, n, menu.clone(), &theme),
                    Row::Played(n) => self.played_row(id, n, menu.clone(), &theme),
                    Row::Nothing => note(
                        crate::i18n::t("La coda è vuota. Fai partire un album o una playlist.")
                            .to_owned(),
                        &theme,
                    ),
                    Row::More(hidden) => note(
                        crate::tr!(
                            "… e altri {hidden} {}",
                            "… and {hidden} more {}",
                            "… e mais {hidden} {}",
                            "… et {hidden} autres {}",
                            "… und {hidden} weitere {}",
                            "… y {hidden} {} más",
                            crate::i18n::t(if hidden == 1 { "brano" } else { "brani" })
                        ),
                        &theme,
                    ),
                    Row::Title => div()
                        .w_full()
                        .h(px(ROW))
                        .px(px(8.))
                        .pb(px(10.))
                        .flex()
                        .items_end()
                        .gap(px(8.))
                        .text_size(px(13.5))
                        .font_weight(FontWeight::BOLD)
                        .child(crate::i18n::t("Ascoltati prima"))
                        .into_any_element(),
                })
                .collect()
        })
        .track_scroll(scroll)
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(8.))
        .pb(px(8.))
        .into_any_element()
    }

    fn next_row(&self, id: &str, n: usize, menu: Option<Menu>, theme: &Theme) -> AnyElement {
        let position = self.first + n;
        let path = &self.next[n];
        let info = label(&self.data, path);
        let group = SharedString::from(format!("{id}-next-{position}"));
        let title = info.title.clone();
        let accent = theme.accent;
        let (drop_on, jump, remove) = (
            self.playback.clone(),
            self.playback.clone(),
            self.playback.clone(),
        );
        // The length; under the mouse, × in its place.
        let end = div()
            .flex_none()
            .relative()
            .w(px(40.))
            .h(px(28.))
            .flex()
            .items_center()
            .justify_end()
            .child(
                div()
                    .pr(px(6.))
                    .group_hover(group.clone(), |s| s.opacity(0.))
                    .children(info.duration.clone()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{group}-remove")))
                    .absolute()
                    .right_0()
                    .top_0()
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .opacity(0.)
                    .group_hover(group.clone(), |s| s.opacity(1.))
                    .hover(|d| d.bg(theme.pressed))
                    .child(icon("close", 12., theme.text))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        remove.update(cx, |p, cx| p.remove_from_queue(position, cx));
                    }),
            );
        row(&group, info, end, path, menu, theme)
            .on_drag(QueueDrag { position, title }, |drag, _, _, cx| {
                cx.new(|_| drag.clone())
            })
            .drag_over::<QueueDrag>(move |style, _, _, _| style.border_t_2().border_color(accent))
            .on_drop(move |drag: &QueueDrag, _, cx| {
                let from = drag.position;
                drop_on.update(cx, |p, cx| p.drop_in_queue(from, position, cx));
            })
            .on_click(move |_, _, cx| {
                jump.update(cx, |p, cx| p.play_queue_position(position, cx));
            })
            .into_any_element()
    }

    /// A click plays it again, right now.
    fn played_row(&self, id: &str, n: usize, menu: Option<Menu>, theme: &Theme) -> AnyElement {
        let item = &self.played[n];
        let info = label(&self.data, &item.path);
        let group = SharedString::from(format!("{id}-played-{n}"));
        let end = div()
            .flex_none()
            .pr(px(6.))
            .child(crate::history::ago(item.at));
        let replay = self.playback.clone();
        let path = item.path.clone();
        row(&group, info, end, &item.path, menu, theme)
            .on_click(move |_, _, cx| {
                let path = path.clone();
                replay.update(cx, |p, cx| {
                    p.play_next(vec![path], cx);
                    p.next(cx);
                });
            })
            .into_any_element()
    }
}

fn note(text: String, theme: &Theme) -> AnyElement {
    div()
        .w_full()
        .h(px(ROW))
        .px(px(8.))
        .flex()
        .items_center()
        .text_size(px(12.5))
        .text_color(theme.muted)
        .child(text)
        .into_any_element()
}

/// A track: cover, title and artist, and `end` on the right in small faint text.
fn row(
    group: &SharedString,
    info: TrackLabel,
    end: impl IntoElement,
    path: &Path,
    menu: Option<Menu>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let path = path.to_path_buf();
    div()
        .id(group.clone())
        .group(group.clone())
        .w_full()
        .h(px(ROW))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(px(12.))
        .cursor_pointer()
        .hover(|d| d.bg(theme.hover))
        .child(cover_with_action(
            info.cover.as_deref(),
            42.,
            8.,
            "play",
            group,
            theme,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .group_hover(group.clone(), |s| s.opacity(HOVERED_TEXT))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .one_line()
                        .child(info.title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .one_line()
                        .child(info.artist),
                ),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(11.5))
                .text_color(theme.faint)
                .child(end),
        )
        .when_some(menu, |d, menu| {
            d.on_mouse_up(MouseButton::Right, move |event, _, cx| {
                menu(path.clone(), event.position, cx)
            })
        })
}

/// A round button of a queue's header.
pub(crate) fn head_button(
    id: &'static str,
    name: &'static str,
    size: f32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(30.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(|d| d.bg(theme.hover))
        .active(|d| d.bg(theme.pressed))
        .child(icon(name, size, theme.muted))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// "Coda", with what comes next under it.
pub(crate) fn head_title(list: &QueueList, size: f32, theme: &Theme) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(1.))
        .child(
            div()
                .font_family(crate::theme::title_font())
                .text_size(px(size))
                .font_weight(FontWeight::BOLD)
                .child(crate::i18n::t("Coda")),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.muted)
                .one_line()
                .child(list.summary()),
        )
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
