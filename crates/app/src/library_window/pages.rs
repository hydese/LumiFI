//! The pages of the library: albums, an album, artists, an artist, all tracks, a playlist,
//! search results and "In riproduzione" with the lyrics.

use std::path::PathBuf;

use crate::zoom::px;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    MouseUpEvent, ObjectFit, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::*, uniform_list,
};
use lumifi_engine::format_time;

use super::parts::{TrackRow, cover, label, row_actions, thousands, track_row};
use super::{CONTENT_PAD, LibraryWindow, SIDEBAR_COMPACT, SIDEBAR_WIDTH, SearchMore};
use crate::lyrics::{Lyrics, LyricsState, current_line};
use crate::playlists::FAVORITES;
use crate::queue_drag::TracksDrag;
use crate::settings_page::Section;
use crate::theme::Theme;
use crate::widgets::{icon, logo};

pub(super) const CARD_MIN: f32 = 150.0;
pub(super) const CARD_GAP: f32 = 18.0;

/// The page title with its count beside it, and a back arrow when there is history.
pub(super) fn page_header(
    title: impl Into<SharedString>,
    count: Option<String>,
    can_go_back: bool,
    theme: &Theme,
    cx: &mut Context<LibraryWindow>,
) -> AnyElement {
    div()
        .flex_none()
        .px(px(CONTENT_PAD))
        .pt(px(22.))
        .pb(px(16.))
        .flex()
        .items_center()
        .gap(px(12.))
        .when(can_go_back, |d| d.child(back_button(theme, cx)))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(10.))
                .min_w_0()
                .child(
                    div()
                        .font_family(crate::theme::title_font())
                        .text_size(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(title.into()),
                )
                .when_some(count, |d, count| {
                    d.child(div().text_color(theme.muted).child(count))
                }),
        )
        .into_any_element()
}

pub(super) fn back_button(theme: &Theme, cx: &mut Context<LibraryWindow>) -> impl IntoElement {
    div()
        .id("back")
        .size(px(30.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme.field)
        .cursor_pointer()
        .hover(|d| d.bg(theme.hover))
        .child(icon("back", 16., theme.text))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.back(cx)))
}

/// The round ▶ that plays a whole page (Brani, an album, a playlist).
pub(super) fn play_round(id: &'static str, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(44.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme.accent)
        .cursor_pointer()
        .hover(|d| d.opacity(0.9))
        .child(icon("play", 18., theme.on_accent))
}

/// The shuffle icon next to it.
pub(super) fn shuffle_icon(id: &'static str, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(36.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|d| d.bg(theme.hover))
        .child(icon("shuffle", 18., theme.text))
}

/// A random position in a list of `len`, for "Casuale".
pub(super) fn random_start(len: usize) -> usize {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_usize(len);
    (h.finish() as usize) % len.max(1)
}

impl LibraryWindow {
    fn content_width(&self, window: &Window, compact: bool) -> f32 {
        let sidebar = if compact {
            SIDEBAR_COMPACT
        } else {
            SIDEBAR_WIDTH
        };
        let queue = if self.queue_open {
            self.queue_width_now
        } else {
            0.0
        };
        crate::zoom::width(window) - sidebar - queue - 2.0 * CONTENT_PAD
    }

    pub(super) fn grid_columns(&self, window: &Window, compact: bool) -> (usize, f32) {
        let width = self.content_width(window, compact);
        let columns = ((width + CARD_GAP) / (CARD_MIN + CARD_GAP))
            .floor()
            .max(2.0) as usize;
        let card = (width - CARD_GAP * (columns as f32 - 1.0)) / columns as f32;
        (columns, card.max(80.0))
    }

    fn empty_state(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let scanning = self.library.read(cx).scan_progress().is_some();
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(logo(72., theme))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if scanning {
                        crate::i18n::t("Sto leggendo la tua musica…")
                    } else {
                        crate::i18n::t("La libreria è vuota")
                    }),
            )
            .when(!scanning, |d| {
                d.child(div().text_color(theme.muted).child(crate::i18n::t(
                    "Scegli nelle impostazioni la cartella dove tieni la musica.",
                )))
                .child(
                    div()
                        .id("empty-settings")
                        .mt(px(4.))
                        .h(px(34.))
                        .px(px(16.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(8.))
                        .bg(theme.accent)
                        .text_color(theme.on_accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .child(icon("folder", 15., theme.on_accent))
                        .child(crate::i18n::t("Scegli le cartelle…"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.show_settings(Some(Section::Library), cx)
                        })),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn track_rows(
        &self,
        key: &str,
        paths: &[PathBuf],
        numbers: Option<Vec<String>>,
        with_album: bool,
        with_cover: bool,
        in_playlist: Option<String>,
        compact: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
        play: impl Fn(&mut Self, usize, &mut Context<Self>) + Clone + 'static,
    ) -> Vec<AnyElement> {
        let data = self.library.read(cx).data();
        let entity = cx.entity().downgrade();
        let list: std::rc::Rc<Vec<PathBuf>> = std::rc::Rc::new(paths.to_vec());
        paths
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let info = label(&data, path);
                let row_key: SharedString = format!("{key}-{i}").into();
                let favorite = self.playlists.read(cx).is_favorite(path);
                let actions = row_actions(
                    &row_key,
                    path.clone(),
                    favorite,
                    in_playlist.clone(),
                    entity.clone(),
                    theme,
                );
                let (current, playing) = self.row_state(path, cx);
                let number = numbers
                    .as_ref()
                    .and_then(|n| n.get(i).cloned())
                    .unwrap_or_else(|| (i + 1).to_string());
                let click_path = path.clone();
                let menu_path = path.clone();
                let in_playlist = in_playlist.clone();
                let play = play.clone();
                let drag = TracksDrag {
                    paths: if self.is_selected(path) && self.selection.len() > 1 {
                        self.selection.clone()
                    } else {
                        vec![path.clone()]
                    },
                    title: info.title.clone(),
                    from: None,
                };
                track_row(
                    TrackRow {
                        key: row_key,
                        number,
                        title: info.title,
                        artist: info.artist,
                        album: with_album.then_some(info.album),
                        album_link: crate::spotify::album_of(path).map(|id| (id, entity.clone())),
                        artist_links: crate::spotify::artists_of(path).map(|a| (a, entity.clone())),
                        cover: with_cover.then_some(info.cover),
                        duration: info.duration,
                        current,
                        playing,
                        actions: Some(actions),
                        selected: self.is_selected(path),
                    },
                    compact,
                    theme,
                )
                .on_click({
                    let list = list.clone();
                    cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if this.select_click(&list, i, event.modifiers(), cx) {
                            return;
                        }
                        let play = play.clone();
                        this.click_track(&click_path, cx, move |this, cx| play(this, i, cx));
                    })
                })
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                        this.track_menu(
                            this.menu_paths(&menu_path),
                            event.position,
                            in_playlist.clone(),
                            cx,
                        )
                    }),
                )
                .on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
                .into_any_element()
            })
            .collect()
    }

    pub(super) fn track_list(
        &self,
        key: &'static str,
        paths: std::rc::Rc<Vec<PathBuf>>,
        in_playlist: Option<String>,
        compact: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::UniformList {
        let data = self.library.read(cx).data();
        let this = cx.entity().downgrade();
        let theme = *theme;
        let (current_path, playing) = self.heard(cx);
        let mut favorites: std::collections::HashSet<PathBuf> = self
            .playlists
            .read(cx)
            .get(FAVORITES)
            .map(|p| p.tracks.iter().cloned().collect())
            .unwrap_or_default();
        favorites.extend(crate::spotify::liked_paths());
        let selected: std::collections::HashSet<PathBuf> = self.selection.iter().cloned().collect();
        let selection = std::rc::Rc::new(self.selection.clone());
        let accent = theme.accent;
        uniform_list(key, paths.len(), move |range, _, _| {
            range
                .map(|i| {
                    let path = &paths[i];
                    let info = label(&data, path);
                    let row_key: SharedString = format!("{key}-{i}").into();
                    let current = current_path.as_deref() == Some(path.as_path());
                    let actions = row_actions(
                        &row_key,
                        path.clone(),
                        favorites.contains(path),
                        in_playlist.clone(),
                        this.clone(),
                        &theme,
                    );
                    let click = this.clone();
                    let menu = this.clone();
                    let list = paths.clone();
                    let click_path = path.clone();
                    let menu_path = path.clone();
                    let in_playlist = in_playlist.clone();
                    let sp_list = in_playlist
                        .as_deref()
                        .and_then(|l| l.strip_prefix("spotify:playlist:"))
                        .map(str::to_owned);
                    let drag = TracksDrag {
                        paths: if selected.contains(path) && selection.len() > 1 {
                            selection.to_vec()
                        } else {
                            vec![path.clone()]
                        },
                        title: info.title.clone(),
                        from: sp_list.clone().map(|id| (id, i)),
                    };
                    let drop_this = this.clone();
                    div()
                        .px(px(CONTENT_PAD - 10.))
                        .when_some(sp_list, |d, list| {
                            d.drag_over::<TracksDrag>(move |style, _, _, _| {
                                style.border_t_2().border_color(accent)
                            })
                            .on_drop(
                                move |drag: &TracksDrag, _, cx| {
                                    let list = list.clone();
                                    let drag = drag.clone();
                                    let _ = drop_this.update(cx, |this, cx| match &drag.from {
                                        Some((from_list, from)) if *from_list == list => {
                                            // Dropped on a row: it goes before that row.
                                            let to = if *from < i { i - 1 } else { i };
                                            this.move_in_spotify_playlist(&list, *from, to, cx)
                                        }
                                        _ => this.add_to_spotify_playlist(&list, drag.paths, cx),
                                    });
                                },
                            )
                        })
                        .child(
                            track_row(
                                TrackRow {
                                    key: row_key,
                                    number: (i + 1).to_string(),
                                    title: info.title,
                                    artist: info.artist,
                                    album: Some(info.album),
                                    album_link: crate::spotify::album_of(path)
                                        .map(|id| (id, this.clone())),
                                    artist_links: crate::spotify::artists_of(path)
                                        .map(|a| (a, this.clone())),
                                    cover: Some(info.cover),
                                    duration: info.duration,
                                    current,
                                    playing: current && playing,
                                    actions: Some(actions),
                                    selected: selected.contains(path),
                                },
                                compact,
                                &theme,
                            )
                            .on_click(move |event, _, cx| {
                                let modifiers = event.modifiers();
                                let list = list.clone();
                                let path = click_path.clone();
                                let _ = click.update(cx, |this, cx| {
                                    if this.select_click(&list, i, modifiers, cx) {
                                        return;
                                    }
                                    this.click_track(&path, cx, move |this, cx| {
                                        this.play_from(list.to_vec(), i, cx)
                                    });
                                });
                            })
                            .on_mouse_up(MouseButton::Right, move |event: &MouseUpEvent, _, cx| {
                                let position = event.position;
                                let p = menu_path.clone();
                                let in_playlist = in_playlist.clone();
                                let _ = menu.update(cx, |this, cx| {
                                    let paths = this.menu_paths(&p);
                                    this.track_menu(paths, position, in_playlist, cx)
                                });
                            })
                            .on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone())),
                        )
                })
                .collect()
        })
        .track_scroll(crate::library_window::autoscroll::shown_list(
            &self.list_scroll,
        ))
    }

    pub(super) fn render_tracks(
        &self,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let data = self.library.read(cx).data();
        let all_paths = |this: &mut Self, cx: &mut Context<Self>| -> Vec<std::path::PathBuf> {
            let data = this.library.read(cx).data();
            data.tracks.iter().map(|t| t.path.clone()).collect()
        };
        let has_tracks = !data.tracks.is_empty();
        // As drawn by Leo: ▶ before the title, shuffle after the count.
        let header = div()
            .flex_none()
            .px(px(CONTENT_PAD))
            .pt(px(22.))
            .pb(px(16.))
            .flex()
            .items_center()
            .gap(px(14.))
            .when(has_tracks, |d| {
                d.child(play_round("tracks-play", theme).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        let paths = all_paths(this, cx);
                        this.play_list_as_set(paths, cx)
                    },
                )))
            })
            .child(
                div()
                    .font_family(crate::theme::title_font())
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .child(crate::i18n::t("Brani")),
            )
            .child(
                div()
                    .mt(px(6.))
                    .text_color(theme.muted)
                    .child(thousands(data.tracks.len())),
            )
            .when(has_tracks, |d| {
                d.child(shuffle_icon("tracks-shuffle", theme).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        let paths = all_paths(this, cx);
                        this.shuffle_list(paths, cx)
                    },
                )))
            });
        if data.tracks.is_empty() {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .child(header)
                .child(self.empty_state(theme, cx))
                .into_any_element();
        }
        let (current_path, playing) = self.heard(cx);
        let this = cx.entity().downgrade();
        let theme = *theme;
        let mut favorites: std::collections::HashSet<std::path::PathBuf> = self
            .playlists
            .read(cx)
            .get(crate::playlists::FAVORITES)
            .map(|p| p.tracks.iter().cloned().collect())
            .unwrap_or_default();
        favorites.extend(crate::spotify::liked_paths());
        let selected: std::collections::HashSet<std::path::PathBuf> =
            self.selection.iter().cloned().collect();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(div().h(px(12.)))
            .child(
                uniform_list("tracks", data.tracks.len(), move |range, _, _| {
                    range
                        .map(|i| {
                            let track = &data.tracks[i];
                            let this = this.clone();
                            let menu = this.clone();
                            let path = track.path.clone();
                            let menu_path = track.path.clone();
                            let album = &data.albums[track.album_index];
                            let current = current_path.as_deref() == Some(track.path.as_path());
                            let row_key: SharedString = format!("track-{i}").into();
                            let actions = row_actions(
                                &row_key,
                                track.path.clone(),
                                favorites.contains(&track.path),
                                None,
                                this.clone(),
                                &theme,
                            );
                            div().px(px(CONTENT_PAD - 10.)).child(
                                track_row(
                                    TrackRow {
                                        key: row_key,
                                        number: (i + 1).to_string(),
                                        title: track.title.clone(),
                                        artist: track.artist.clone(),
                                        album: Some(track.album.clone()),
                                        album_link: None,
                                        artist_links: None,
                                        cover: Some(album.cover.clone()),
                                        duration: track.duration.map(format_time),
                                        current,
                                        playing: current && playing,
                                        actions: Some(actions),
                                        selected: selected.contains(&track.path),
                                    },
                                    compact,
                                    &theme,
                                )
                                .on_click(move |event, _, cx| {
                                    let modifiers = event.modifiers();
                                    let _ = this.update(cx, |this, cx| {
                                        if modifiers.shift || modifiers.secondary() {
                                            let list: Vec<std::path::PathBuf> = this
                                                .library
                                                .read(cx)
                                                .data()
                                                .tracks
                                                .iter()
                                                .map(|t| t.path.clone())
                                                .collect();
                                            this.select_click(&list, i, modifiers, cx);
                                            return;
                                        }
                                        this.select_anchor = Some(i);
                                        if !this.selection.is_empty() {
                                            this.selection.clear();
                                        }
                                        this.click_track(&path, cx, |this, cx| {
                                            let data = this.library.read(cx).data();
                                            let paths = data
                                                .tracks
                                                .iter()
                                                .map(|t| t.path.clone())
                                                .collect();
                                            this.play_from(paths, i, cx)
                                        })
                                    });
                                })
                                .on_mouse_up(
                                    MouseButton::Right,
                                    move |event: &MouseUpEvent, _, cx| {
                                        let position = event.position;
                                        let p = menu_path.clone();
                                        let _ = menu.update(cx, |this, cx| {
                                            let paths = this.menu_paths(&p);
                                            this.track_menu(paths, position, None, cx)
                                        });
                                    },
                                ),
                            )
                        })
                        .collect()
                })
                .track_scroll(crate::library_window::autoscroll::shown_list(
                    &self.tracks_scroll,
                ))
                .flex_1(),
            )
            .into_any_element()
    }

    /// The automatic playlist of one of the library's folders: every track in it, in folder
    /// order.
    pub(super) fn folder_list(
        &self,
        folder: &std::path::Path,
        cx: &gpui::App,
    ) -> crate::playlists::Playlist {
        let data = self.library.read(cx).data();
        let mut tracks: Vec<PathBuf> = data
            .tracks
            .iter()
            .filter(|t| t.path.starts_with(folder))
            .map(|t| t.path.clone())
            .collect();
        tracks.sort();
        crate::playlists::Playlist {
            name: folder_name(folder),
            tracks,
        }
    }

    pub(super) fn render_folder(
        &self,
        folder: &std::path::Path,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let list = self.folder_list(folder, cx);
        self.render_list(list, true, theme, compact, cx)
    }

    /// A playlist page. `automatic`: a folder's playlist, which follows the folder and cannot
    /// be renamed or edited.
    fn render_list(
        &self,
        list: crate::playlists::Playlist,
        automatic: bool,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = list.name.as_str();
        let favorites = list.is_favorites() && !automatic;
        let count = list.tracks.len();
        let paths = list.tracks.clone();
        let list_name = list.name.clone();
        let rows = self
            .track_list(
                "playlist-track",
                std::rc::Rc::new(paths.clone()),
                (!automatic).then(|| list_name.clone()),
                compact,
                theme,
                cx,
            )
            .flex_1();
        let play_paths = paths.clone();
        let shuffle_paths = paths.clone();
        // The header stays on top; only the tracks scroll (and only the visible ones are drawn).
        div()
            .id("playlist-page")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(CONTENT_PAD))
                    .pt(px(22.))
                    .flex()
                    .items_end()
                    .gap(px(22.))
                    .child(
                        div()
                            .size(px(150.))
                            .flex_none()
                            .rounded(px(10.))
                            .bg(if favorites { theme.accent } else { theme.surface })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(
                                if favorites {
                                    "heart-filled"
                                } else if automatic {
                                    "folder"
                                } else {
                                    "playlist"
                                },
                                56.,
                                if favorites { theme.on_accent } else { theme.faint },
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .child(if automatic { "CARTELLA" } else { "PLAYLIST" }),
                            )
                            .child(
                                div()
                                    .font_family(crate::theme::title_font())
                                    .text_size(px(30.))
                                    .font_weight(FontWeight::BOLD)
                                    .truncate()
                                    .child(list.name.clone()),
                            )
                            .child(div().text_color(theme.muted).child(format!(
                                "{count} {}",
                                crate::i18n::t(if count == 1 { "brano" } else { "brani" })
                            )))
                            .when(count > 0, |d| {
                                d.child(
                                    div()
                                        .mt(px(10.))
                                        .flex()
                                        .gap(px(10.))
                                        .items_center()
                                        .child(
                                            play_round("playlist-play", theme)
                                                .on_click(cx.listener(
                                                    move |this, _: &ClickEvent, _, cx| {
                                                        this.play_list_as_set(play_paths.clone(), cx)
                                                    },
                                                )),
                                        )
                                        .child(
                                            shuffle_icon("playlist-shuffle", theme)
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, _, cx| {
                                                    this.shuffle_list(shuffle_paths.clone(), cx)
                                                },
                                            )),
                                        ),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(CONTENT_PAD - 10.))
                    .pt(px(24.))
                    .when(count == 0, |d| {
                        d.child(
                            div()
                                .px(px(10.))
                                .py(px(20.))
                                .text_color(theme.muted)
                                .child(if automatic {
                                    crate::i18n::t("In questa cartella non c'è ancora musica.")
                                } else if name == FAVORITES {
                                    crate::i18n::t("Tocca il cuore accanto a un brano, o tasto destro › Aggiungi ai Preferiti.")
                                } else {
                                    crate::i18n::t("Tasto destro su un brano o un album › Aggiungi a questa playlist.")
                                }),
                        )
                    }),
            )
            .when(count > 0, |d| d.child(rows))
            .into_any_element()
    }

    /// "Cerca" with nothing written yet: what can be searched, and big tiles to browse.
    fn render_search_start(
        &self,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let signed_in = self.spotify.read(cx).signed_in();
        let hint = if signed_in {
            crate::i18n::t(
                "Scrivi nel campo qui sopra: brani, album, artisti e playlist di Spotify e i brani del computer.",
            )
        } else {
            crate::i18n::t("Scrivi nel campo qui sopra per cercare tra i brani del computer.")
        };
        let colours = &crate::themes::FAMILY;
        let mut tiles: Vec<(&'static str, &'static str, super::Page)> = Vec::new();
        if signed_in {
            tiles.push((
                "search-liked",
                crate::i18n::t("Brani che ti piacciono"),
                super::Page::SpLiked,
            ));
            tiles.push((
                "search-lists",
                crate::i18n::t("Playlist Spotify"),
                super::Page::SpPlaylists,
            ));
            tiles.push((
                "search-albums",
                crate::i18n::t("Album"),
                super::Page::SpAlbums,
            ));
            tiles.push((
                "search-artists",
                crate::i18n::t("Artisti"),
                super::Page::SpArtists,
            ));
        }
        tiles.push((
            "search-tracks",
            crate::i18n::t("Brani sul computer"),
            super::Page::Tracks,
        ));
        let tile_size = if compact { 150. } else { 200. };
        div()
            .id("search-start")
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&crate::library_window::autoscroll::keyed("search-start"))
            .px(px(CONTENT_PAD))
            .pt(px(28.))
            .pb(px(40.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(if compact { 38. } else { 56. }))
                    .font_family(crate::theme::display_font(cx))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .child(crate::i18n::t("Cerca")),
            )
            .child(div().text_color(theme.muted).child(hint))
            .child(
                div()
                    .mt(px(26.))
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .child(crate::i18n::t("Sfoglia")),
            )
            .child(div().mt(px(6.)).flex().flex_wrap().gap(px(16.)).children(
                tiles.into_iter().enumerate().map(|(i, (id, label, page))| {
                    let colour = &colours[(i * 3 + 1) % colours.len()];
                    div()
                        .id(id)
                        .w(px(tile_size))
                        .h(px(tile_size * 0.62))
                        .p(px(16.))
                        .rounded(px(18.))
                        .bg(gpui::rgb(colour.fill))
                        .text_color(gpui::rgb(colour.on))
                        .text_size(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .cursor_pointer()
                        .hover(|d| d.opacity(0.88))
                        .child(label)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.go_root(page.clone(), cx)
                        }))
                }),
            ))
            .into_any_element()
    }

    pub(super) fn render_search(
        &self,
        theme: &Theme,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const TOP: usize = 5;
        let _ = window;
        let query = self.search.read(cx).text().to_owned();
        if query.trim().is_empty() {
            return self.render_search_start(theme, compact, cx);
        }
        let data = self.library.read(cx).data();
        let found = data.search(&query);
        let more = self.search_more;
        let header = page_header(
            crate::tr!(
                "Risultati per «{}»",
                "Results for “{}”",
                "Resultados para “{}”",
                "Résultats pour « {} »",
                "Ergebnisse für „{}“",
                "Resultados de «{}»",
                query.trim()
            ),
            None,
            more.is_some(),
            theme,
            cx,
        );
        // Spotify first, then the computer's tracks.
        let spotify_found = if more.is_none() {
            self.render_sp_found(theme, cx)
        } else {
            None
        };
        let searching_spotify = self.spotify.read(cx).signed_in();
        if found.tracks.is_empty() && spotify_found.is_none() {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .child(header)
                .child(div().px(px(CONTENT_PAD)).text_color(theme.muted).child(
                    if searching_spotify {
                        crate::i18n::t("Cerco su Spotify…")
                    } else {
                        crate::i18n::t("Nessun brano corrisponde.")
                    },
                ))
                .into_any_element();
        }
        let all_tracks: Vec<PathBuf> = found
            .tracks
            .iter()
            .map(|&i| data.tracks[i].path.clone())
            .collect();
        let shown_tracks = match more {
            Some(SearchMore::Tracks) => all_tracks.len(),
            None => all_tracks.len().min(TOP),
        };
        let rows = self.track_rows(
            "search-track",
            &all_tracks[..shown_tracks],
            None,
            true,
            true,
            None,
            compact,
            theme,
            cx,
            {
                let paths = all_tracks.clone();
                move |this, i, cx| this.play_from(paths.clone(), i, cx)
            },
        );
        let total = all_tracks.len();
        div()
            .id("search-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&crate::library_window::autoscroll::keyed("search-page"))
            .pb(px(24.))
            .child(header)
            .children(spotify_found)
            .when(shown_tracks > 0, |d| {
                d.child(
                    div()
                        .px(px(CONTENT_PAD))
                        .pt(px(8.))
                        .pb(px(10.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(17.))
                                .font_weight(FontWeight::BOLD)
                                .child(crate::i18n::t("Brani sul computer")),
                        )
                        .when(more.is_none() && total > TOP, |d| {
                            d.child(
                                div()
                                    .id("more-tracks")
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .cursor_pointer()
                                    .hover(|d| d.text_color(theme.text))
                                    .child(crate::tr!(
                                        "Mostra tutti ({total})",
                                        "Show all ({total})",
                                        "Mostrar tudo ({total})",
                                        "Tout afficher ({total})",
                                        "Alle anzeigen ({total})",
                                        "Mostrar todo ({total})"
                                    ))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.search_more = Some(SearchMore::Tracks);
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .child(div().px(px(CONTENT_PAD - 10.)).pb(px(14.)).children(rows))
            })
            .into_any_element()
    }

    /// "In riproduzione": the big cover, the title, and the lyrics (or what comes next).
    pub(super) fn render_now_playing(
        &mut self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let playback = self.playback.read(cx);
        let Some(now) = playback.now() else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted)
                .child(crate::i18n::t("Niente in riproduzione."))
                .into_any_element();
        };
        let title = now.title.clone();
        let artist = now.artist.clone().unwrap_or_else(|| now.subtitle.clone());
        let album = now.album.clone();
        let cover_image = now.cover.clone();
        let position = playback.position();
        let (queue, at) = playback.upcoming();
        let kicker = match &album {
            Some(album) => format!(
                "{} · BRANO {} DI {}",
                album.to_uppercase(),
                at + 1,
                queue.len()
            ),
            None => format!("BRANO {} DI {}", at + 1, queue.len()),
        };
        let lyrics_state = self.lyrics.read(cx).state.clone();
        let lyrics_view: AnyElement = match lyrics_state {
            LyricsState::Found(Lyrics::Synced(lines)) => {
                let current = current_line(&lines, position);
                if current != self.last_lyric_line {
                    self.last_lyric_line = current;
                    if let Some(line) = current {
                        // Keep a couple of lines above the current one in view.
                        self.lyrics_scroll.scroll_to_item(line.saturating_sub(2));
                    }
                }
                div()
                    .id("lyrics")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&crate::library_window::autoscroll::shown(
                        &self.lyrics_scroll,
                    ))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .children(lines.into_iter().enumerate().map(|(i, (time, text))| {
                        let is_current = Some(i) == current;
                        let past = current.is_some_and(|c| i < c);
                        div()
                            .id(("lyric", i))
                            .text_size(px(22.))
                            .line_height(px(30.))
                            .font_weight(FontWeight::BOLD)
                            .cursor_pointer()
                            .text_color(if is_current { theme.text } else { theme.muted })
                            .when(past, |d| d.opacity(0.45))
                            .child(if text.is_empty() {
                                "♪".to_owned()
                            } else {
                                text
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.playback.update(cx, |p, cx| p.seek_to(time, cx))
                            }))
                    }))
                    .into_any_element()
            }
            LyricsState::Found(Lyrics::Plain(text)) => div()
                .id("lyrics")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&crate::library_window::autoscroll::keyed("lyrics-page"))
                .text_size(px(17.))
                .line_height(px(27.))
                .text_color(theme.muted)
                .children(
                    text.lines()
                        .map(|l| div().child(l.to_owned()))
                        .collect::<Vec<_>>(),
                )
                .into_any_element(),
            state => {
                let data = self.library.read(cx).data();
                let message = match state {
                    LyricsState::Loading => crate::i18n::t("Cerco il testo…"),
                    _ => crate::i18n::t("Testo non disponibile per questo brano."),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(div().text_color(theme.muted).child(message))
                    .when(queue.len() > at + 1, |d| {
                        d.child(
                            div()
                                .pt(px(10.))
                                .border_t_1()
                                .border_color(theme.hairline)
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .pt(px(6.))
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.muted)
                                        .child("PROSSIMI"),
                                )
                                .children(queue.iter().skip(at + 1).take(5).map(|path| {
                                    let info = label(&data, path);
                                    div()
                                        .py(px(4.))
                                        .flex()
                                        .justify_between()
                                        .gap(px(12.))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .child(format!("{} · {}", info.title, info.artist)),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_color(theme.muted)
                                                .child(info.duration.unwrap_or_default()),
                                        )
                                })),
                        )
                    })
                    .into_any_element()
            }
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .gap(px(48.))
            .pl(px(56.))
            .pr(px(32.))
            .py(px(28.))
            .child(
                div()
                    .size(px(380.))
                    .flex_none()
                    .rounded(px(14.))
                    .overflow_hidden()
                    .shadow_lg()
                    .map(|d| match cover_image {
                        Some(image) => d.child(
                            img(image)
                                .size_full()
                                .rounded(px(14.))
                                .object_fit(ObjectFit::Cover),
                        ),
                        None => d.child(cover(None, Some(380.), 14., theme)),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    // The lyrics take the room up to the right edge (they used to stop at 620).
                    .max_w(px(980.))
                    .flex()
                    .flex_col()
                    .gap(px(22.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .truncate()
                                    .child(kicker),
                            )
                            .child(
                                div()
                                    .text_size(px(36.))
                                    .line_height(px(47.))
                                    .font_weight(FontWeight::BOLD)
                                    .line_clamp(2)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .text_color(theme.muted)
                                    .child(artist),
                            ),
                    )
                    .child(lyrics_view),
            )
            .into_any_element()
    }
}

pub(super) fn folder_name(folder: &std::path::Path) -> String {
    folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.display().to_string())
}
