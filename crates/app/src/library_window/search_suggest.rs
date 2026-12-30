//! The quick results under the search field while typing: a few tracks, artists, albums and
//! playlists, at once; Enter (or "Tutti i risultati") opens the full results page.

use std::path::PathBuf;
use std::rc::Rc;

use crate::zoom::px;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::*,
};

use super::parts::cover;
use super::spotify_pages::cover_of;
use super::{LibraryWindow, Page};
use crate::spotify::{self, catalog};
use crate::theme::Theme;
use crate::widgets::OneLine as _;
use crate::widgets::icon;

/// How many of each kind the quick results show.
const TRACKS: usize = 4;
const LOCAL: usize = 3;
const OTHERS: usize = 2;

/// One line of the quick results.
struct Item {
    key: String,
    picture: Option<PathBuf>,
    round: bool,
    title: SharedString,
    subtitle: SharedString,
    action: Action,
}

enum Action {
    /// Play the list from this track.
    Play(Rc<Vec<PathBuf>>, usize),
    Open(Page),
}

impl LibraryWindow {
    /// Opens the quick results under the field (when there is something typed).
    pub(super) fn open_suggest(&mut self, cx: &mut Context<Self>) {
        let typed = !self.search.read(cx).text().trim().is_empty();
        let open = typed && self.page != Page::Search;
        if self.suggest_open != open {
            self.suggest_open = open;
            cx.notify();
        }
    }

    pub(super) fn close_suggest(&mut self, cx: &mut Context<Self>) {
        if self.suggest_open {
            self.suggest_open = false;
            cx.notify();
        }
    }

    /// The full results page for what is typed.
    pub(super) fn show_all_results(&mut self, cx: &mut Context<Self>) {
        self.suggest_open = false;
        self.search_more = None;
        self.go(Page::Search, cx);
        cx.notify();
    }

    fn suggest_items(&self, cx: &mut Context<Self>) -> (Vec<Item>, bool) {
        let query = self.search.read(cx).text().trim().to_owned();
        let mut items = Vec::new();
        let spotify = self.spotify.read(cx);
        let signed_in = spotify.signed_in();
        let found = spotify
            .found
            .clone()
            .filter(|f| f.query.trim() == query)
            .unwrap_or_default();
        let waiting = signed_in
            && spotify
                .found
                .as_ref()
                .is_none_or(|f| f.query.trim() != query);
        let data = self.library.read(cx).data();

        // Spotify's tracks, then the computer's.
        let tracks: Rc<Vec<PathBuf>> = Rc::new(
            found
                .tracks
                .iter()
                .map(|t| spotify::track_path(t))
                .collect(),
        );
        for (i, path) in tracks.iter().enumerate().take(TRACKS) {
            let info = super::parts::label(&data, path);
            items.push(Item {
                key: format!("t{i}"),
                picture: info.cover,
                round: false,
                title: info.title,
                subtitle: crate::tr!(
                    "Brano · {}",
                    "Song · {}",
                    "Música · {}",
                    "Titre · {}",
                    "Song · {}",
                    "Canción · {}",
                    info.artist
                )
                .into(),
                action: Action::Play(tracks.clone(), i),
            });
        }
        let c = catalog().read().ok();
        for id in found.artists.iter().take(OTHERS) {
            if let Some(a) = c.as_ref().and_then(|c| c.artist(id)) {
                items.push(Item {
                    key: format!("ar{id}"),
                    picture: cover_of(a.image.as_deref()),
                    round: true,
                    title: a.name.clone().into(),
                    subtitle: crate::i18n::t("Artista").into(),
                    action: Action::Open(Page::SpArtist(id.clone())),
                });
            }
        }
        for id in found.albums.iter().take(OTHERS) {
            if let Some(a) = c.as_ref().and_then(|c| c.album(id)) {
                let artists = c
                    .as_ref()
                    .map(|c| {
                        a.artists
                            .iter()
                            .filter_map(|ar| c.artist(ar).map(|x| x.name.clone()))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                items.push(Item {
                    key: format!("al{id}"),
                    picture: cover_of(a.image.as_deref()),
                    round: false,
                    title: a.name.clone().into(),
                    subtitle: if artists.is_empty() {
                        crate::i18n::t("Album").into()
                    } else {
                        crate::tr!(
                            "Album · {artists}",
                            "Album · {artists}",
                            "Álbum · {artists}",
                            "Album · {artists}",
                            "Album · {artists}",
                            "Álbum · {artists}"
                        )
                        .into()
                    },
                    action: Action::Open(Page::SpAlbum(id.clone())),
                });
            }
        }
        for p in found.people.iter().take(OTHERS) {
            let Some(id) = p.uri.strip_prefix("spotify:user:") else {
                continue;
            };
            items.push(Item {
                key: format!("us{id}"),
                picture: cover_of(p.image.as_deref()),
                round: true,
                title: p.name.clone().into(),
                subtitle: crate::i18n::t("Profilo").into(),
                action: Action::Open(Page::SpUser(id.to_owned())),
            });
        }
        // The account's own playlists whose name matches, then Spotify's.
        let words: Vec<String> = crate::library::fold(&query)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let mut lists: Vec<String> = c
            .as_ref()
            .map(|c| {
                c.playlists
                    .iter()
                    .filter(|p| {
                        let name = crate::library::fold(&p.name);
                        !words.is_empty() && words.iter().all(|w| name.contains(w.as_str()))
                    })
                    .map(|p| p.id.clone())
                    .take(OTHERS)
                    .collect()
            })
            .unwrap_or_default();
        for id in &found.playlists {
            if lists.len() >= OTHERS {
                break;
            }
            if !lists.contains(id) {
                lists.push(id.clone());
            }
        }
        for id in lists {
            if let Some(p) = c.as_ref().and_then(|c| c.playlist(&id)) {
                items.push(Item {
                    key: format!("pl{id}"),
                    picture: cover_of(p.image.as_deref()),
                    round: false,
                    title: p.name.clone().into(),
                    subtitle: crate::i18n::t("Playlist").into(),
                    action: Action::Open(Page::SpPlaylist(id.clone())),
                });
            }
        }
        drop(c);
        let local = data.search(&query);
        let local_paths: Rc<Vec<PathBuf>> = Rc::new(
            local
                .tracks
                .iter()
                .map(|&i| data.tracks[i].path.clone())
                .collect(),
        );
        for (i, path) in local_paths.iter().enumerate().take(LOCAL) {
            let info = super::parts::label(&data, path);
            items.push(Item {
                key: format!("l{i}"),
                picture: info.cover,
                round: false,
                title: info.title,
                subtitle: crate::tr!(
                    "Sul computer · {}",
                    "On this computer · {}",
                    "No computador · {}",
                    "Sur l'ordinateur · {}",
                    "Auf diesem Computer · {}",
                    "En el ordenador · {}",
                    info.artist
                )
                .into(),
                action: Action::Play(local_paths.clone(), i),
            });
        }
        (items, waiting)
    }

    /// The quick results, to put under the search field; nothing when closed.
    pub(super) fn render_suggest(
        &self,
        width: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.suggest_open || self.page == Page::Search {
            return None;
        }
        let query = self.search.read(cx).text().trim().to_owned();
        if query.is_empty() {
            return None;
        }
        let (items, waiting) = self.suggest_items(cx);
        let rows = items.into_iter().map(|item| {
            let Item {
                key,
                picture,
                round,
                title,
                subtitle,
                action,
            } = item;
            let action = Rc::new(action);
            div()
                .id(SharedString::from(format!("suggest-{key}")))
                .h(px(52.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(10.))
                .cursor_pointer()
                .hover(|d| d.bg(theme.hover))
                .child(cover(
                    picture.as_deref(),
                    Some(38.),
                    if round { 19. } else { 6. },
                    theme,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .one_line()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted)
                                .one_line()
                                .child(subtitle),
                        ),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.suggest_open = false;
                    match action.as_ref() {
                        Action::Play(list, i) => this.play_from(list.to_vec(), *i, cx),
                        Action::Open(page) => this.go(page.clone(), cx),
                    }
                    cx.notify();
                }))
        });
        let all = div()
            .id("suggest-all")
            .h(px(40.))
            .px(px(10.))
            .mt(px(4.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(10.))
            .cursor_pointer()
            .text_color(theme.muted)
            .hover(|d| d.bg(theme.hover).text_color(theme.text))
            .child(icon("search", 14., theme.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::tr!(
                        "Tutti i risultati per «{query}»",
                        "All results for “{query}”",
                        "Todos os resultados para “{query}”",
                        "Tous les résultats pour « {query} »",
                        "Alle Ergebnisse für „{query}“",
                        "Todos los resultados de «{query}»"
                    )),
            )
            .child(div().text_size(px(11.)).child(crate::i18n::t("Invio")))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_all_results(cx)));
        let rows: Vec<_> = rows.collect();
        let empty = rows.is_empty();
        Some(
            div()
                .id("search-suggest")
                .w(px(width))
                .max_h(px(520.))
                .overflow_y_scroll()
                .p(px(6.))
                .rounded(px(14.))
                .bg(theme.raised)
                .border_1()
                .border_color(theme.hairline)
                .text_color(theme.text)
                .text_size(px(13.))
                .shadow(vec![gpui::BoxShadow {
                    color: gpui::hsla(0., 0., 0., if theme.dark { 0.5 } else { 0.16 }),
                    offset: gpui::point(gpui::px(0.), gpui::px(12.)),
                    blur_radius: gpui::px(32.),
                    spread_radius: gpui::px(0.),
                }])
                .when(empty, |d| {
                    d.child(div().px(px(10.)).py(px(10.)).text_color(theme.muted).child(
                        if waiting {
                            crate::i18n::t("Cerco…")
                        } else {
                            crate::i18n::t("Nessun risultato.")
                        },
                    ))
                })
                .children(rows)
                .child(all)
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_suggest(cx)))
                .into_any_element(),
        )
    }
}
