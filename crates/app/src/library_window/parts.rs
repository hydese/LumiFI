//! Small pieces of the library window: covers, track rows, bars and the right-click menu.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::zoom::px;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    Pixels, Point, SharedString, Styled, StyledImage, Window, div, img, prelude::*,
};

use super::LibraryWindow;
use crate::library::LibraryData;
use crate::theme::Theme;
use crate::widgets::icon;

pub const ROW_HEIGHT: f32 = 56.0;
pub const NUMBER_WIDTH: f32 = 32.0;
pub const DURATION_WIDTH: f32 = 64.0;

/// 2418 → "2.418", as Italians write it.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(match crate::i18n::current() {
                crate::i18n::Language::English => ',',
                // A space that doesn't break.
                crate::i18n::Language::French => '\u{202f}',
                _ => '.',
            });
        }
        out.push(c);
    }
    out
}

/// A square cover from the thumbnail cache, or the LumiFi waves when there is none.
pub fn cover(path: Option<&Path>, size: Option<f32>, radius: f32, theme: &Theme) -> AnyElement {
    let frame = div()
        .flex_none()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(theme.surface)
        .map(|d| match size {
            Some(size) => d.size(px(size)),
            None => d.w_full().h_full(),
        });
    match path {
        Some(path) => frame
            .child(
                // The image itself takes the corners: the frame alone does not clip it.
                img(path.to_path_buf())
                    .size_full()
                    .rounded(px(radius))
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element(),
        None => frame
            .flex()
            .items_center()
            .justify_center()
            .child(icon("waves", size.unwrap_or(120.) * 0.45, theme.faint))
            .into_any_element(),
    }
}

/// A queue row's cover: with the mouse on the row (`group`) it darkens and shows what a click
/// does, "play" or "pause".
pub fn cover_with_action(
    path: Option<&Path>,
    size: f32,
    radius: f32,
    action: &'static str,
    group: &SharedString,
    theme: &Theme,
) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(cover(path, Some(size), radius, theme))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius))
                .bg(gpui::rgba(0x0000008c))
                .opacity(0.)
                .group_hover(group.clone(), |s| s.opacity(1.))
                .child(icon(action, 18., gpui::rgb(0xffffff))),
        )
}

/// How much a queue row's text fades under the mouse.
pub const HOVERED_TEXT: f32 = 0.65;

/// The round accent button shown over covers under the mouse.
pub fn play_dot(size: f32, theme: &Theme) -> gpui::Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(theme.accent)
        .flex()
        .items_center()
        .justify_center()
        .shadow_md()
        .child(icon("play", size * 0.42, theme.on_accent))
}

/// A 4-pixel bar with a round knob, as in the design's player bar.
pub fn knob_bar(fraction: f32, theme: &Theme) -> impl IntoElement {
    let fraction = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(4.))
        .rounded(px(2.))
        .bg(theme.track)
        .relative()
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction))
                .rounded(px(2.))
                .bg(theme.text),
        )
        .child(
            div()
                .absolute()
                .top(px(-4.))
                .left(gpui::relative(fraction))
                .ml(px(-6.))
                .size(px(12.))
                .rounded_full()
                .bg(theme.text),
        )
}

pub fn plain_bar(fraction: f32, height: f32, theme: &Theme) -> impl IntoElement {
    div()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(theme.track)
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction.clamp(0.0, 1.0)))
                .rounded_full()
                .bg(theme.accent),
        )
}

/// Title, artist, cover and length for any file, from the library when it is there.
pub struct TrackLabel {
    pub title: SharedString,
    pub artist: SharedString,
    pub album: SharedString,
    pub cover: Option<PathBuf>,
    pub duration: Option<String>,
}

pub fn label(data: &LibraryData, path: &Path) -> TrackLabel {
    if let Some(d) = crate::spotify::describe(path) {
        return TrackLabel {
            title: d.title,
            artist: d.artist,
            album: d.album,
            cover: d.cover,
            duration: d.duration.map(lumifi_engine::format_time),
        };
    }
    match data.by_path.get(path) {
        Some(&i) => {
            let t = &data.tracks[i];
            TrackLabel {
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
                cover: data.albums[t.album_index].cover.clone(),
                duration: t.duration.map(lumifi_engine::format_time),
            }
        }
        None => TrackLabel {
            title: path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
                .into(),
            artist: path
                .parent()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
                .into(),
            album: SharedString::default(),
            cover: None,
            duration: None,
        },
    }
}

/// Artists' names with their Spotify ids.
pub type Artists = Vec<(String, String)>;

/// What one row of a track list shows.
pub struct TrackRow {
    pub key: SharedString,
    pub number: String,
    pub title: SharedString,
    pub artist: SharedString,
    /// The album column; `None` on an album's own page.
    pub album: Option<SharedString>,
    /// Clicking the album name opens this Spotify album's page.
    pub album_link: Option<(String, gpui::WeakEntity<LibraryWindow>)>,
    /// Each artist's name opens that Spotify artist's page: names with ids.
    pub artist_links: Option<(Artists, gpui::WeakEntity<LibraryWindow>)>,
    /// A small cover before the title.
    pub cover: Option<Option<PathBuf>>,
    pub duration: Option<String>,
    /// This row's track is the one loaded.
    pub current: bool,
    /// ...and it is playing (not paused).
    pub playing: bool,
    /// The heart and the ⋯ button, shown under the mouse.
    pub actions: Option<AnyElement>,
    /// Picked with Ctrl/⌘+click or Shift+click.
    pub selected: bool,
}

/// The heart (always visible on a favourite, otherwise under the mouse) and the ⋯ menu button
/// of a track row. Neither click reaches the row.
pub fn row_actions(
    key: &SharedString,
    path: PathBuf,
    favorite: bool,
    in_playlist: Option<String>,
    this: gpui::WeakEntity<LibraryWindow>,
    theme: &Theme,
) -> AnyElement {
    let group = SharedString::from(format!("row-{key}"));
    let stop = |_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut gpui::App| cx.stop_propagation();
    let heart_path = path.clone();
    let heart_this = this.clone();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .child(
            div()
                .id(SharedString::from(format!("{key}-heart")))
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|d| d.bg(theme.hover))
                .when(!favorite, |d| {
                    d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))
                })
                .child(if favorite {
                    icon("heart-filled", 15., theme.accent)
                } else {
                    icon("heart", 15., theme.muted)
                })
                .on_mouse_down(gpui::MouseButton::Left, stop)
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let path = heart_path.clone();
                    let _ = heart_this.update(cx, |this, cx| {
                        this.playlists
                            .update(cx, |p, cx| p.toggle_favorite(&path, cx))
                    });
                }),
        )
        .child(
            div()
                .id(SharedString::from(format!("{key}-more")))
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|d| d.bg(theme.hover))
                .opacity(0.)
                .group_hover(group, |s| s.opacity(1.))
                .child(icon("more", 15., theme.muted))
                .on_mouse_down(gpui::MouseButton::Left, stop)
                .on_click(move |event, _, cx| {
                    cx.stop_propagation();
                    let position = event.position();
                    let path = path.clone();
                    let in_playlist = in_playlist.clone();
                    let _ = this.update(cx, |this, cx| {
                        let paths = this.menu_paths(&path);
                        this.track_menu(paths, position, in_playlist, cx)
                    });
                }),
        )
        .into_any_element()
}
/// A text link: the pointer, a drawn underline under the mouse (gpui does not restyle text on
/// hover), and a click that does not reach the row under it.
fn link(
    id: SharedString,
    text: String,
    theme: &Theme,
    open: impl Fn(&mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let line = theme.text;
    let group = SharedString::from(format!("{id}-link"));
    div()
        .id(id)
        .group(group.clone())
        .relative()
        .flex_none()
        .cursor_pointer()
        .child(text)
        .child(
            div()
                .absolute()
                .bottom(px(0.))
                .left_0()
                .right_0()
                .h(px(1.))
                .group_hover(group, move |d| d.bg(line)),
        )
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            open(cx);
        })
}

/// The artists of a track, each a link to its page, separated by commas.
pub fn artist_links(
    key: &SharedString,
    artists: Vec<(String, String)>,
    this: gpui::WeakEntity<LibraryWindow>,
    theme: &Theme,
) -> gpui::Div {
    let count = artists.len();
    div()
        .min_w_0()
        .flex()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(12.))
        .text_color(theme.muted)
        .children(artists.into_iter().enumerate().map(|(i, (name, id))| {
            let this = this.clone();
            div()
                .flex()
                .flex_none()
                .child(link(
                    SharedString::from(format!("{key}-artist-{i}")),
                    name,
                    theme,
                    move |cx| {
                        let id = id.clone();
                        let _ = this.update(cx, |this, cx| this.go(super::Page::SpArtist(id), cx));
                    },
                ))
                .when(i + 1 < count, |d| {
                    d.child(div().flex_none().child(",\u{a0}"))
                })
        }))
}

/// The small label that shows under the mouse on a button.
struct Tip(SharedString);

impl gpui::Render for Tip {
    fn render(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        let theme = Theme::current(window, cx);
        div()
            .px(px(9.))
            .py(px(5.))
            .rounded(px(8.))
            .bg(theme.raised)
            .border_1()
            .border_color(theme.hairline)
            .text_size(px(12.))
            .text_color(theme.text)
            .child(self.0.clone())
    }
}

pub fn tip(text: impl Into<SharedString>, cx: &mut gpui::App) -> gpui::AnyView {
    use gpui::AppContext as _;
    let text = text.into();
    cx.new(|_| Tip(text)).into()
}

/// The blocks of a page that scrolls, stacked: the ones far from what is on screen are left as
/// empty room of the same height, so a long page costs as much as a short one. `key` names the
/// page and `scroll` is its own scrolling.
pub fn only_near(
    key: &'static str,
    scroll: &gpui::ScrollHandle,
    window: &gpui::Window,
    blocks: Vec<AnyElement>,
) -> Vec<AnyElement> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    /// Where each block was last drawn: its top in the page, and its height.
    type Places = Rc<RefCell<HashMap<usize, (f32, f32)>>>;
    /// A page's places, with the width and the number of blocks they are good for.
    type Page = ((f32, usize), Places);
    thread_local! {
        static PAGES: RefCell<HashMap<&'static str, Page>> = RefCell::default();
    }
    let good_for = (
        f32::from(window.viewport_size().width) * f32::from(window.rem_size()),
        blocks.len(),
    );
    let places = PAGES.with(|pages| {
        let mut pages = pages.borrow_mut();
        let page = pages.entry(key).or_default();
        if page.0 != good_for {
            *page = (good_for, Places::default());
        }
        page.1.clone()
    });
    let view = f32::from(window.viewport_size().height);
    let from = -f32::from(scroll.offset().y);
    blocks
        .into_iter()
        .enumerate()
        .map(|(i, block)| {
            let known = places.borrow().get(&i).copied();
            let far = known.filter(|(top, height)| {
                top + height < from - 1.5 * view || *top > from + 2.5 * view
            });
            let (places, scroll) = (places.clone(), scroll.clone());
            let measure = gpui::canvas(
                move |bounds, _, _| {
                    let top = f32::from(bounds.top() - scroll.bounds().top() - scroll.offset().y);
                    places
                        .borrow_mut()
                        .insert(i, (top, f32::from(bounds.size.height)));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0();
            div()
                .relative()
                .flex_none()
                .w_full()
                .map(|d| match far {
                    Some((_, height)) => d.h(gpui::px(height)),
                    None => d.child(block),
                })
                .child(measure)
                .into_any_element()
        })
        .collect()
}

/// A row of cards that goes on past the right edge: it slides sideways with the arrows that
/// show at its sides under the mouse, or with Shift and the wheel. `cover` is the cards'
/// picture size, to put the arrows in its middle.
pub fn carousel(
    key: &str,
    pad: f32,
    cover: f32,
    this: gpui::WeakEntity<LibraryWindow>,
    _theme: &Theme,
    cards: impl IntoIterator<Item = AnyElement>,
) -> AnyElement {
    let handle = super::autoscroll::sideways(key);
    let offset = f32::from(handle.offset().x);
    let end = -f32::from(handle.max_offset().width);
    // `cover` is also each card's width.
    let group = SharedString::from(format!("row-{key}"));
    let arrow = |back: bool| {
        let handle = handle.clone();
        let this = this.clone();
        div()
            .id(SharedString::from(format!(
                "{key}-{}",
                if back { "back" } else { "on" }
            )))
            .absolute()
            .top(px(cover / 2. - 20.))
            .map(|d| {
                if back {
                    d.left(px((pad - 20.).max(4.)))
                } else {
                    d.right(px((pad - 20.).max(4.)))
                }
            })
            .size(px(40.))
            .rounded_full()
            // White, to stand out on any cover.
            .bg(gpui::white())
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.45),
                offset: gpui::point(gpui::px(0.), gpui::px(4.)),
                blur_radius: gpui::px(14.),
                spread_radius: gpui::px(0.),
            }])
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .opacity(0.)
            .group_hover(group.clone(), |s| s.opacity(1.))
            .hover(|d| d.bg(gpui::rgb(0xe6e6e6)))
            .child(icon(
                if back {
                    "chevron-left"
                } else {
                    "chevron-right"
                },
                22.,
                gpui::rgb(0x141414),
            ))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                // Most of a row's width at a time.
                let width = f32::from(handle.bounds().size.width) * 0.8;
                let step = if back { width } else { -width };
                let handle = handle.clone();
                let _ = this.update(cx, |this, cx| this.glide_row(handle, step, window, cx));
            })
    };
    // Only the cards in view (and a few either side) are laid out and drawn: the rest are an
    // empty space as wide as they are. A long row costs no more than a short one, which keeps
    // every repaint quick (menus, hovers).
    let mut cards: Vec<AnyElement> = cards.into_iter().collect();
    let count = cards.len();
    let view = f32::from(handle.bounds().size.width);
    let (first, last) = if view <= 0. || count == 0 {
        (0, count.min(12))
    } else {
        // The width of one card on screen, from the row's own length.
        let step = (view - end) / count as f32;
        let first = ((-offset / step).floor() as usize).saturating_sub(3);
        let shown = (view / step).ceil() as usize + 6;
        (first.min(count), (first + shown).min(count))
    };
    let space = |k: usize| {
        div()
            .flex_none()
            .w(px(
                k as f32 * cover + k.saturating_sub(1) as f32 * super::pages::CARD_GAP
            ))
            .into_any_element()
    };
    let after = count - last;
    let shown: Vec<AnyElement> = cards.drain(first..last).collect();
    div()
        .relative()
        .group(group.clone())
        .child(
            div()
                .id(SharedString::from(key.to_owned()))
                .flex()
                .gap(px(super::pages::CARD_GAP))
                .overflow_x_scroll()
                .track_scroll(&handle)
                .px(px(pad))
                .when(first > 0, |d| d.child(space(first)))
                .children(shown)
                .when(after > 0, |d| d.child(space(after))),
        )
        .when(offset < -1., |d| d.child(arrow(true)))
        .when(offset > end + 1., |d| d.child(arrow(false)))
        .into_any_element()
}

/// A playlist owner's name that opens their profile (Spotify itself and unknown owners stay
/// plain text).
pub fn owner_link(
    key: &SharedString,
    username: &str,
    this: gpui::WeakEntity<LibraryWindow>,
    theme: &Theme,
) -> gpui::Div {
    let name = crate::spotify::catalog()
        .read()
        .map(|c| c.owner_name(username))
        .unwrap_or_default();
    let line = div()
        .flex()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(12.))
        .text_color(theme.muted);
    if username.is_empty() || username.eq_ignore_ascii_case("spotify") || name.is_empty() {
        return line.child(name);
    }
    let username = username.to_owned();
    line.child(link(
        SharedString::from(format!("{key}-owner")),
        name,
        theme,
        move |cx| {
            let id = username.clone();
            let _ = this.update(cx, |this, cx| this.go(super::Page::SpUser(id), cx));
        },
    ))
}

/// One row of a track list. Under the mouse the number turns into ▶ (or ⏸ on the track that is
/// playing); the loaded track shows the waves in the accent colour.
pub fn track_row(row: TrackRow, compact: bool, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let group = SharedString::from(format!("row-{}", row.key));
    let hover_icon = if row.playing { "pause" } else { "play" };
    div()
        .id(gpui::ElementId::Name(row.key.clone()))
        .group(group.clone())
        .h(px(ROW_HEIGHT))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(14.))
        .rounded(px(14.))
        .cursor_pointer()
        .when(row.selected, |d| d.bg(theme.accent_soft))
        .when(!row.selected, |d| d.hover(|d| d.bg(theme.hover)))
        .child(
            div()
                .w(px(NUMBER_WIDTH))
                .h_full()
                .flex_none()
                .relative()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_end()
                        .text_color(theme.muted)
                        .group_hover(group.clone(), |s| s.opacity(0.))
                        .map(|d| {
                            if row.current {
                                d.child(icon("waves", 18., theme.accent))
                            } else {
                                d.child(row.number)
                            }
                        }),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_end()
                        .opacity(0.)
                        .group_hover(group, |s| s.opacity(1.))
                        .child(icon(hover_icon, 13., theme.text)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(12.))
                .when_some(row.cover, |d, path| {
                    d.child(cover(path.as_deref(), Some(40.), 10., theme))
                })
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .truncate()
                                .when(row.current, |d| {
                                    d.text_color(theme.accent_text)
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .child(row.title),
                        )
                        .child(match row.artist_links {
                            Some((artists, this)) => {
                                artist_links(&row.key, artists, this, theme).into_any_element()
                            }
                            None => div()
                                .text_size(px(12.))
                                .text_color(theme.muted)
                                .truncate()
                                .child(row.artist)
                                .into_any_element(),
                        }),
                ),
        )
        .when_some(row.album.filter(|_| !compact), |d, album| {
            let line = theme.text;
            let link = row.album_link;
            d.child(
                div().flex_1().min_w_0().flex().child(
                    div()
                        .id("album")
                        .group("album")
                        .relative()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .truncate()
                        .child(album)
                        .when_some(link, |d, (id, this)| {
                            // The album's name is a link; its click does not play the row.
                            // (The underline is drawn: gpui does not restyle text on hover.)
                            d.cursor_pointer()
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(1.))
                                        .left_0()
                                        .right_0()
                                        .h(px(1.))
                                        .group_hover("album", move |d| d.bg(line)),
                                )
                                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation()
                                })
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    let id = id.clone();
                                    let _ = this.update(cx, |this, cx| {
                                        this.go(super::Page::SpAlbum(id), cx)
                                    });
                                })
                        }),
                ),
            )
        })
        .children(row.actions)
        .child(
            div()
                .w(px(DURATION_WIDTH))
                .pr(px(14.))
                .flex_none()
                .flex()
                .justify_end()
                .text_color(theme.muted)
                .text_size(px(12.5))
                .child(row.duration.unwrap_or_default()),
        )
}

// The right-click menu ----------------------------------------------------------------------

pub type MenuAction = Rc<dyn Fn(&mut LibraryWindow, &mut Window, &mut Context<LibraryWindow>)>;

pub struct MenuItem {
    pub label: SharedString,
    pub icon: Option<&'static str>,
    pub action: MenuAction,
    /// A line above this item.
    pub separated: bool,
    pub danger: bool,
    /// Opens the list of playlists beside the menu (see `Menu::pick`).
    pub opens_pick: bool,
}

impl MenuItem {
    pub fn new(
        label: impl Into<SharedString>,
        icon: Option<&'static str>,
        action: impl Fn(&mut LibraryWindow, &mut Window, &mut Context<LibraryWindow>) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            icon,
            action: Rc::new(action),
            separated: false,
            danger: false,
            opens_pick: false,
        }
    }

    pub fn opens_pick(mut self) -> Self {
        self.opens_pick = true;
        self
    }

    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

pub struct Menu {
    pub position: Point<Pixels>,
    pub items: Vec<MenuItem>,
    /// The songs "Add to playlist" would add, and the playlist they are shown in (left out).
    pub pick: Option<(Vec<PathBuf>, Option<String>)>,
    /// The list of playlists is open beside the menu.
    pub pick_open: bool,
}
