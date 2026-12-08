//! The Spotify pages of the library, as in the design ("Libreria · playlist di Spotify"): liked
//! songs, a playlist, saved albums, an album, followed artists, an artist; and the card that
//! asks to sign in.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div,
    prelude::*, px, uniform_list,
};

use super::pages::{CARD_GAP, back_button, page_header};
use super::parts::{cover, play_dot, thousands};
use super::{CONTENT_PAD, LibraryWindow, Page};
use crate::queue_drag::TracksDrag;
use crate::spotify::{self, Status, catalog, covers};
use crate::theme::Theme;
use crate::widgets::icon;

/// What a Spotify track list page says above its tracks.
struct ListHeader {
    kicker: &'static str,
    title: String,
    subtitle: String,
    cover: Option<PathBuf>,
    /// Liked songs: the heart instead of a picture.
    liked: bool,
    round: bool,
    /// A Spotify playlist: its id, and whether the account can change it.
    playlist: Option<(String, bool)>,
}

fn total_time(paths: &[PathBuf]) -> String {
    let ms: u64 = catalog()
        .read()
        .map(|c| {
            paths
                .iter()
                .filter_map(|p| spotify::track_id(p))
                .filter_map(|id| c.tracks.get(id))
                .map(|t| t.duration_ms)
                .sum()
        })
        .unwrap_or(0);
    let minutes = ms / 60_000;
    if minutes >= 60 {
        format!("{} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

fn count_text(n: usize) -> String {
    format!(
        "{} {}",
        thousands(n),
        crate::i18n::t(if n == 1 { "brano" } else { "brani" })
    )
}

pub(super) fn cover_of(url: Option<&str>) -> Option<PathBuf> {
    url.and_then(covers::cover_path)
}

/// "Riproduci" and "Casuale", the pill buttons of the design.
pub(super) fn pill(
    id: &'static str,
    label: &'static str,
    icon_name: &'static str,
    main: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(36.))
        .pl(px(if main { 12. } else { 14. }))
        .pr(px(if main { 16. } else { 14. }))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(18.))
        .cursor_pointer()
        .text_size(px(13.))
        .map(|d| {
            if main {
                d.bg(theme.accent)
                    .text_color(theme.on_accent)
                    .font_weight(FontWeight::BOLD)
                    .hover(|d| d.opacity(0.9))
            } else {
                d.border_1()
                    .border_color(theme.hairline)
                    .hover(|d| d.bg(theme.hover))
            }
        })
        .child(icon(
            icon_name,
            14.,
            if main { theme.on_accent } else { theme.text },
        ))
        .child(label)
}

/// A pill that stays lit while it is on (shuffle, as in Spotify).
pub(super) fn toggle_pill(
    id: &'static str,
    label: &'static str,
    icon_name: &'static str,
    on: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    if !on {
        return pill(id, label, icon_name, false, theme);
    }
    div()
        .id(id)
        .h(px(36.))
        .px(px(14.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(18.))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(theme.accent_soft)
        .text_color(theme.accent_text)
        .border_1()
        .border_color(theme.accent)
        .child(icon(icon_name, 14., theme.accent_text))
        .child(label)
}

impl LibraryWindow {
    fn sp_signed_in(&self, cx: &Context<Self>) -> bool {
        self.spotify.read(cx).signed_in()
    }

    /// The card shown on a Spotify page while not signed in.
    pub(super) fn render_spotify_sign_in(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let status = self.spotify.read(cx).status.clone();
        let (title, text): (&str, String) = match &status {
            Status::SigningIn => (crate::i18n::t("Accedi nel browser"), spotify::core::phase()),
            Status::Connecting => (crate::i18n::t("Collegamento a Spotify…"), crate::i18n::t("Un attimo.").into()),
            Status::Failed(error) => (crate::i18n::t("Spotify non è collegato"), error.clone()),
            _ => (
                crate::i18n::t("Ascolta Spotify in LumiFi"),
                crate::i18n::t("Accedi con il tuo account Spotify Premium: le tue playlist e i brani che ti piacciono compaiono qui, e suonano con l'equalizzatore e tutto il resto di LumiFi.").into(),
            ),
        };
        let busy = matches!(status, Status::SigningIn | Status::Connecting);
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .p(px(CONTENT_PAD))
            .child(
                div()
                    .w(px(420.))
                    .p(px(28.))
                    .rounded(px(16.))
                    .bg(theme.raised)
                    .border_1()
                    .border_color(theme.hairline)
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(icon("note", 34., theme.accent))
                    .child(
                        div()
                            .font_family(crate::theme::title_font())
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .child(title.to_owned()),
                    )
                    .child(
                        div()
                            .text_color(theme.muted)
                            .line_height(px(20.))
                            .child(text),
                    )
                    .child(
                        div()
                            .pt(px(6.))
                            .flex()
                            .gap(px(8.))
                            .when(!busy, |d| {
                                d.child(
                                    pill(
                                        "sp-sign-in",
                                        crate::i18n::t("Accedi con Spotify"),
                                        "external",
                                        true,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, _, cx| {
                                            this.spotify.update(cx, |s, cx| s.sign_in(cx))
                                        },
                                    )),
                                )
                            })
                            .when(status == Status::SigningIn, |d| {
                                d.child(
                                    pill(
                                        "sp-cancel",
                                        crate::i18n::t("Annulla"),
                                        "close",
                                        false,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, _, cx| {
                                            this.spotify.update(cx, |s, cx| s.cancel_sign_in(cx))
                                        },
                                    )),
                                )
                            }),
                    )
                    .child(div().text_size(px(11.5)).text_color(theme.faint).child(
                        crate::i18n::t(
                            "Serve Spotify Premium. Ognuno accede con il proprio account.",
                        ),
                    )),
            )
            .into_any_element()
    }

    /// A page of Spotify tracks under a header (liked songs, a playlist, an album).
    #[allow(clippy::too_many_arguments)]
    fn sp_list_page(
        &self,
        key: &'static str,
        header: ListHeader,
        paths: Vec<PathBuf>,
        loading: bool,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = paths.len();
        let connected = self.sp_signed_in(cx);
        let can_go_back = !self.history.is_empty();
        let play = paths.clone();
        let shuffle = paths.clone();
        let shuffle_on = self.playback.read(cx).is_shuffled();
        let in_playlist = header
            .playlist
            .as_ref()
            .filter(|(_, editable)| *editable)
            .map(|(id, _)| format!("spotify:playlist:{id}"));
        let rows = self
            .track_list(key, Rc::new(paths), in_playlist, compact, theme, cx)
            .flex_1();
        let saved = header.playlist.as_ref().is_some_and(|(id, _)| {
            catalog()
                .read()
                .is_ok_and(|c| c.playlists.iter().any(|p| &p.id == id))
        });
        let edit_id = header
            .playlist
            .as_ref()
            .filter(|(_, editable)| *editable)
            .map(|(id, _)| id.clone());
        let follow_id = header
            .playlist
            .as_ref()
            .filter(|_| !saved)
            .map(|(id, _)| id.clone());
        // The cover, big and rounded, lifted off the page by its shadow.
        let side = if compact { 140. } else { 184. };
        let radius = if header.round { side / 2. } else { 26. };
        let picture = match (&header.cover, header.liked) {
            (_, true) => div()
                .size(px(side))
                .flex_none()
                .rounded(px(radius))
                .bg(theme.accent)
                .flex()
                .items_center()
                .justify_center()
                .child(icon("heart-filled", side * 0.36, theme.on_accent))
                .into_any_element(),
            (Some(path), _) => cover(Some(path), Some(side), radius, theme),
            (None, _) => div()
                .size(px(side))
                .flex_none()
                .rounded(px(radius))
                .bg(theme.hover)
                .flex()
                .items_center()
                .justify_center()
                .child(icon("note", side * 0.3, theme.faint))
                .into_any_element(),
        };
        let picture = div()
            .flex_none()
            .rounded(px(radius))
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., if theme.dark { 0.45 } else { 0.18 }),
                offset: gpui::point(px(0.), px(20.)),
                blur_radius: px(50.),
                spread_radius: px(0.),
            }])
            .child(picture);
        div()
            .id(key)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(CONTENT_PAD))
                    .pt(px(26.))
                    .pb(px(4.))
                    .flex()
                    .items_end()
                    .gap(px(24.))
                    .child(picture)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .when(can_go_back, |d| d.child(back_button(theme, cx)))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.muted)
                                            .child(header.kicker),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(crate::theme::title_font())
                                    .text_size(px(if compact { 38. } else { 56. }))
                                    // Room for the tails of "g" and "p", cut otherwise.
                                    .line_height(px(if compact { 50. } else { 73. }))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .truncate()
                                    .child(header.title),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(theme.muted)
                                    .child(header.subtitle),
                            )
                            .when(count > 0 || edit_id.is_some() || follow_id.is_some(), |d| {
                                d.child(
                                    div()
                                        .pt(px(4.))
                                        .flex()
                                        .gap(px(8.))
                                        .when(count > 0, |d| {
                                            d.child(
                                                pill("sp-play", crate::i18n::t("Riproduci"), "play", true, theme)
                                                    .on_click(cx.listener(
                                                        move |this, _: &ClickEvent, _, cx| {
                                                            this.play_list_as_set(play.clone(), cx)
                                                        },
                                                    )),
                                            )
                                        })
                                        .when(count > 0, |d| {
                                            d.child(
                                                toggle_pill(
                                                    "sp-shuffle",
                                                    crate::i18n::t("Casuale"),
                                                    "shuffle",
                                                    shuffle_on,
                                                    theme,
                                                )
                                                .on_click(cx.listener(
                                                    move |this, _: &ClickEvent, _, cx| {
                                                        this.shuffle_list(shuffle.clone(), cx)
                                                    },
                                                )),
                                            )
                                        })
                                        .when_some(edit_id.clone(), |d, id| {
                                            d.child(
                                                pill("sp-edit", crate::i18n::t("Modifica"), "edit", false, theme)
                                                    .on_click(cx.listener(
                                                        move |this, _: &ClickEvent, window, cx| {
                                                            this.open_sp_editor(
                                                                Some(id.clone()),
                                                                window,
                                                                cx,
                                                            )
                                                        },
                                                    )),
                                            )
                                        })
                                        .when_some(follow_id.clone(), |d, id| {
                                            d.child(
                                                pill(
                                                    "sp-follow",
                                                    crate::i18n::t("Salva nella libreria"),
                                                    "plus",
                                                    false,
                                                    theme,
                                                )
                                                .on_click(cx.listener(
                                                    move |this, _: &ClickEvent, _, cx| {
                                                        this.follow_sp_playlist(&id, cx)
                                                    },
                                                )),
                                            )
                                        }),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(CONTENT_PAD - 10.))
                    .pt(px(20.))
                    .when(count == 0, |d| {
                        d.child(div().px(px(10.)).py(px(20.)).text_color(theme.muted).child(
                            if loading && !connected {
                                crate::i18n::t("Spotify non è collegato: questi brani arrivano appena si collega.")
                            } else if loading {
                                crate::i18n::t("Caricamento da Spotify…")
                            } else {
                                crate::i18n::t("Qui non c'è ancora niente.")
                            },
                        ))
                    }),
            )
            .when(count > 0, |d| d.child(rows))
            .into_any_element()
    }

    pub(super) fn render_sp_liked(
        &self,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.sp_signed_in(cx) && catalog().read().is_ok_and(|c| c.liked.is_empty()) {
            return self.render_spotify_sign_in(theme, cx);
        }
        let (paths, user) = catalog()
            .read()
            .map(|c| {
                (
                    c.liked_paths(),
                    c.user.as_ref().map(|u| u.name.clone()).unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        let syncing = self.spotify.read(cx).syncing;
        let subtitle = format!(
            "{user} · {} · {}",
            count_text(paths.len()),
            total_time(&paths)
        );
        self.sp_list_page(
            "sp-liked",
            ListHeader {
                kicker: crate::i18n::t("PLAYLIST DI SPOTIFY"),
                title: crate::i18n::t("Brani che ti piacciono").into(),
                subtitle,
                cover: None,
                liked: true,
                round: false,
                playlist: None,
            },
            paths,
            syncing,
            theme,
            compact,
            cx,
        )
    }

    pub(super) fn render_sp_playlist(
        &mut self,
        id: &str,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.spotify.update(cx, |s, cx| s.load_playlist(id, cx));
        let playlist = catalog().read().ok().and_then(|c| c.playlist(id).cloned());
        let Some(playlist) = playlist else {
            return self.sp_loading(theme, cx);
        };
        let paths: Vec<PathBuf> = playlist
            .tracks
            .iter()
            .map(|t| spotify::track_path(t))
            .collect();
        let shown = if playlist.loaded {
            paths.len()
        } else {
            playlist.total.max(paths.len())
        };
        let owner = catalog()
            .read()
            .map(|c| c.owner_name(&playlist.owner))
            .unwrap_or_default();
        let mut parts = vec![owner, count_text(shown)];
        if !paths.is_empty() {
            parts.push(total_time(&paths));
        }
        let subtitle = parts
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        self.sp_list_page(
            "sp-playlist",
            ListHeader {
                kicker: crate::i18n::t("PLAYLIST DI SPOTIFY"),
                title: playlist.name.clone(),
                subtitle,
                cover: cover_of(playlist.image.as_deref()),
                liked: false,
                round: false,
                playlist: Some((playlist.id.clone(), playlist.editable)),
            },
            paths,
            !playlist.loaded,
            theme,
            compact,
            cx,
        )
    }

    pub(super) fn render_sp_album(
        &mut self,
        id: &str,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.spotify.update(cx, |s, cx| s.load_album(id, cx));
        let album = catalog().read().ok().and_then(|c| c.album(id).cloned());
        let Some(album) = album else {
            return self.sp_loading(theme, cx);
        };
        let paths: Vec<PathBuf> = album
            .tracks
            .iter()
            .map(|t| spotify::track_path(t))
            .collect();
        let mut subtitle = album.artists.join(", ");
        if !album.year.is_empty() {
            subtitle.push_str(&format!(" · {}", album.year));
        }
        if !paths.is_empty() {
            subtitle.push_str(&format!(
                " · {} · {}",
                count_text(paths.len()),
                total_time(&paths)
            ));
        }
        self.sp_list_page(
            "sp-album",
            ListHeader {
                kicker: crate::i18n::t("ALBUM SU SPOTIFY"),
                title: album.name.clone(),
                subtitle,
                cover: cover_of(album.image.as_deref()),
                liked: false,
                round: false,
                playlist: None,
            },
            paths,
            album.tracks.is_empty(),
            theme,
            compact,
            cx,
        )
    }

    pub(super) fn render_sp_artist(
        &mut self,
        id: &str,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.spotify.update(cx, |s, cx| s.load_artist(id, cx));
        let (artist, page) = catalog()
            .read()
            .map(|c| (c.artist(id).cloned(), c.artist_pages.get(id).cloned()))
            .unwrap_or_default();
        let Some(artist) = artist else {
            return self.sp_loading(theme, cx);
        };
        let page = page.unwrap_or_default();
        let paths: Vec<PathBuf> = page.top.iter().map(|t| spotify::track_path(t)).collect();
        let albums = page.albums.clone();
        let theme_copy = *theme;
        let this = cx.entity().downgrade();
        let list = self.sp_list_page(
            "sp-artist",
            ListHeader {
                kicker: crate::i18n::t("ARTISTA SU SPOTIFY"),
                title: artist.name.clone(),
                subtitle: if paths.is_empty() {
                    String::new()
                } else {
                    crate::tr!("Popolari · {}", "Popular · {}", count_text(paths.len()))
                },
                cover: cover_of(artist.image.as_deref()),
                liked: false,
                round: true,
                playlist: None,
            },
            paths,
            page.top.is_empty() && page.albums.is_empty(),
            theme,
            compact,
            cx,
        );
        if albums.is_empty() {
            return list;
        }
        // The albums in a row under the popular tracks.
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(list)
            .child(
                div()
                    .flex_none()
                    .px(px(CONTENT_PAD))
                    .pt(px(10.))
                    .pb(px(14.))
                    .border_t_1()
                    .border_color(theme.hairline)
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted)
                            .child("ALBUM"),
                    )
                    .child(
                        div()
                            .id("sp-artist-albums")
                            .flex()
                            .gap(px(CARD_GAP))
                            .overflow_x_scroll()
                            .children(albums.iter().map(|id| {
                                Self::sp_album_card(id, 120., &theme_copy, this.clone())
                            })),
                    ),
            )
            .into_any_element()
    }

    fn sp_loading(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(page_header(
                crate::i18n::t("Spotify"),
                None,
                !self.history.is_empty(),
                theme,
                cx,
            ))
            .child(
                div()
                    .px(px(CONTENT_PAD))
                    .text_color(theme.muted)
                    .child(crate::i18n::t("Caricamento da Spotify…")),
            )
            .into_any_element()
    }

    pub(super) fn sp_album_card(
        id: &str,
        card: f32,
        theme: &Theme,
        this: WeakEntity<Self>,
    ) -> AnyElement {
        let album = catalog().read().ok().and_then(|c| c.album(id).cloned());
        let Some(album) = album else {
            return div().into_any_element();
        };
        let group = SharedString::from(format!("sp-album-{id}"));
        let play = this.clone();
        let play_id = id.to_owned();
        let open_id = id.to_owned();
        div()
            .id(SharedString::from(format!("sp-album-{id}")))
            .group(group.clone())
            .w(px(card))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .size(px(card))
                    .child(cover(
                        cover_of(album.image.as_deref()).as_deref(),
                        Some(card),
                        18.,
                        theme,
                    ))
                    .child(
                        div()
                            .id(SharedString::from(format!("sp-album-play-{id}")))
                            .absolute()
                            .right(px(8.))
                            .bottom(px(8.))
                            .opacity(0.)
                            .group_hover(group, |s| s.opacity(1.))
                            .child(play_dot(36., theme))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let id = play_id.clone();
                                let _ = play.update(cx, |this, cx| this.play_sp_album(&id, cx));
                            }),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(album.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .truncate()
                            .child(album.artists.join(", ")),
                    ),
            )
            .on_click(move |_, _, cx| {
                let id = open_id.clone();
                let _ = this.update(cx, |this, cx| this.go(Page::SpAlbum(id), cx));
            })
            .into_any_element()
    }

    /// Plays an album from its card: its tracks if known, otherwise once they arrive.
    fn play_sp_album(&mut self, id: &str, cx: &mut Context<Self>) {
        let tracks = catalog()
            .read()
            .ok()
            .and_then(|c| c.album(id).map(|a| a.tracks.clone()))
            .unwrap_or_default();
        if tracks.is_empty() {
            self.spotify.update(cx, |s, cx| s.load_album(id, cx));
            self.go(Page::SpAlbum(id.to_owned()), cx);
            return;
        }
        let paths = tracks.iter().map(|t| spotify::track_path(t)).collect();
        self.play_list_as_set(paths, cx);
    }

    pub(super) fn render_sp_albums(
        &self,
        theme: &Theme,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.sp_signed_in(cx) && catalog().read().is_ok_and(|c| c.saved_albums.is_empty()) {
            return self.render_spotify_sign_in(theme, cx);
        }
        let ids: Vec<String> = catalog()
            .read()
            .map(|c| c.saved_albums.clone())
            .unwrap_or_default();
        let header = page_header(
            crate::i18n::t("Album su Spotify"),
            Some(thousands(ids.len())),
            false,
            theme,
            cx,
        );
        let (columns, card) = self.grid_columns(window, compact);
        let rows = ids.len().div_ceil(columns);
        let this = cx.entity().downgrade();
        let theme = *theme;
        let ids = Rc::new(ids);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .when(ids.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(CONTENT_PAD))
                        .text_color(theme.muted)
                        .child(crate::i18n::t(
                            "Gli album che salvi su Spotify compaiono qui.",
                        )),
                )
            })
            .child(
                uniform_list("sp-albums", rows, move |range, _, _| {
                    range
                        .map(|row| {
                            let start = row * columns;
                            let end = (start + columns).min(ids.len());
                            div()
                                .px(px(CONTENT_PAD))
                                .pb(px(22.))
                                .flex()
                                .gap(px(CARD_GAP))
                                .children(
                                    ids[start..end].iter().map(|id| {
                                        Self::sp_album_card(id, card, &theme, this.clone())
                                    }),
                                )
                        })
                        .collect()
                })
                .track_scroll(self.albums_scroll.clone())
                .flex_1(),
            )
            .into_any_element()
    }

    pub(super) fn sp_artist_card(
        id: &str,
        card: f32,
        theme: &Theme,
        this: WeakEntity<Self>,
    ) -> AnyElement {
        let artist = catalog().read().ok().and_then(|c| c.artist(id).cloned());
        let Some(artist) = artist else {
            return div().into_any_element();
        };
        let open_id = id.to_owned();
        div()
            .id(SharedString::from(format!("sp-artist-{id}")))
            .w(px(card))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .child(cover(
                cover_of(artist.image.as_deref()).as_deref(),
                Some(card),
                card / 2.,
                theme,
            ))
            .child(
                div()
                    .w_full()
                    .text_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(artist.name.clone()),
            )
            .on_click(move |_, _, cx| {
                let id = open_id.clone();
                let _ = this.update(cx, |this, cx| this.go(Page::SpArtist(id), cx));
            })
            .into_any_element()
    }

    pub(super) fn render_sp_artists(
        &self,
        theme: &Theme,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.sp_signed_in(cx) && catalog().read().is_ok_and(|c| c.followed.is_empty()) {
            return self.render_spotify_sign_in(theme, cx);
        }
        let ids: Vec<String> = catalog()
            .read()
            .map(|c| c.followed.clone())
            .unwrap_or_default();
        let header = page_header(
            crate::i18n::t("Artisti su Spotify"),
            Some(thousands(ids.len())),
            false,
            theme,
            cx,
        );
        let (columns, card) = self.grid_columns(window, compact);
        let rows = ids.len().div_ceil(columns);
        let this = cx.entity().downgrade();
        let theme = *theme;
        let ids = Rc::new(ids);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .when(ids.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(CONTENT_PAD))
                        .text_color(theme.muted)
                        .child(crate::i18n::t(
                            "Gli artisti che segui su Spotify compaiono qui.",
                        )),
                )
            })
            .child(
                uniform_list("sp-artists", rows, move |range, _, _| {
                    range
                        .map(|row| {
                            let start = row * columns;
                            let end = (start + columns).min(ids.len());
                            div()
                                .px(px(CONTENT_PAD))
                                .pb(px(22.))
                                .flex()
                                .gap(px(CARD_GAP))
                                .children(
                                    ids[start..end].iter().map(|id| {
                                        Self::sp_artist_card(id, card, &theme, this.clone())
                                    }),
                                )
                        })
                        .collect()
                })
                .track_scroll(self.artists_scroll.clone())
                .flex_1(),
            )
            .into_any_element()
    }

    /// The Spotify part of the search results: the tracks first, then albums, artists and
    /// playlists in rows of cards.
    pub(super) fn render_sp_found(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The user's own playlists whose name matches: at once, before Spotify answers.
        let query = self.search.read(cx).text().to_owned();
        let words: Vec<String> = crate::library::fold(&query)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let mine: Vec<String> = if words.is_empty() {
            Vec::new()
        } else {
            catalog()
                .read()
                .map(|c| {
                    let mut lists: Vec<&crate::spotify::catalog::SpPlaylist> = c
                        .playlists
                        .iter()
                        .filter(|p| {
                            let name = crate::library::fold(&p.name);
                            words.iter().all(|w| name.contains(w.as_str()))
                        })
                        .collect();
                    lists.sort_by_key(|p| std::cmp::Reverse(c.played_at(&p.id)));
                    lists.into_iter().map(|p| p.id.clone()).take(12).collect()
                })
                .unwrap_or_default()
        };
        let mut found = self
            .spotify
            .read(cx)
            .found
            .clone()
            .filter(|f| f.query.trim() == query.trim())
            .unwrap_or_default();
        found.playlists.retain(|p| !mine.contains(p));
        if mine.is_empty()
            && found.tracks.is_empty()
            && found.albums.is_empty()
            && found.artists.is_empty()
            && found.playlists.is_empty()
        {
            return None;
        }
        let this = cx.entity().downgrade();
        let theme_copy = *theme;
        let tracks: Vec<PathBuf> = found
            .tracks
            .iter()
            .map(|t| spotify::track_path(t))
            .collect();
        let section = |label: &'static str| {
            div()
                .pt(px(14.))
                .pb(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(label)
        };
        let row = |id: &'static str| {
            div()
                .id(id)
                .flex()
                .gap(px(CARD_GAP))
                .overflow_x_scroll()
                .pb(px(4.))
        };
        let data = self.library.read(cx).data();
        let (current, playing) = self.heard(cx);
        let list = Rc::new(tracks.clone());
        Some(
            div()
                .px(px(CONTENT_PAD))
                .pb(px(10.))
                .flex()
                .flex_col()
                .when(!mine.is_empty(), |d| {
                    d.child(section(crate::i18n::t("LE TUE PLAYLIST"))).child(
                        row("sp-found-mine").children(
                            mine.iter().map(|id| {
                                Self::sp_playlist_card(id, 120., &theme_copy, this.clone())
                            }),
                        ),
                    )
                })
                .when(!tracks.is_empty(), |d| {
                    d.child(section(crate::i18n::t("SU SPOTIFY · BRANI")))
                })
                .children(tracks.iter().enumerate().take(6).map(|(i, path)| {
                    let info = super::parts::label(&data, path);
                    let list = list.clone();
                    let open = this.clone();
                    let menu = this.clone();
                    let menu_path = path.clone();
                    let is_current = current.as_deref() == Some(path.as_path());
                    super::parts::track_row(
                        super::parts::TrackRow {
                            key: format!("sp-found-{i}").into(),
                            number: (i + 1).to_string(),
                            title: info.title,
                            artist: info.artist,
                            album: Some(info.album),
                            album_link: None,
                            cover: Some(info.cover),
                            duration: info.duration,
                            current: is_current,
                            playing: is_current && playing,
                            actions: None,
                            selected: false,
                        },
                        true,
                        &theme_copy,
                    )
                    .on_click(move |_, _, cx| {
                        let list = list.clone();
                        let _ = open.update(cx, |this, cx| this.play_from(list.to_vec(), i, cx));
                    })
                    .on_mouse_up(
                        MouseButton::Right,
                        move |event: &gpui::MouseUpEvent, _, cx| {
                            let position = event.position;
                            let path = menu_path.clone();
                            let _ = menu.update(cx, |this, cx| {
                                this.track_menu(vec![path], position, None, cx)
                            });
                        },
                    )
                    .into_any_element()
                }))
                .when(!found.albums.is_empty(), |d| {
                    d.child(section("ALBUM")).child(
                        row("sp-found-albums").children(
                            found
                                .albums
                                .iter()
                                .map(|id| Self::sp_album_card(id, 120., &theme_copy, this.clone())),
                        ),
                    )
                })
                .when(!found.artists.is_empty(), |d| {
                    d.child(section("ARTISTI")).child(
                        row("sp-found-artists").children(
                            found.artists.iter().map(|id| {
                                Self::sp_artist_card(id, 110., &theme_copy, this.clone())
                            }),
                        ),
                    )
                })
                .when(!found.playlists.is_empty(), |d| {
                    d.child(section("PLAYLIST")).child(
                        row("sp-found-playlists").children(
                            found.playlists.iter().map(|id| {
                                Self::sp_playlist_card(id, 120., &theme_copy, this.clone())
                            }),
                        ),
                    )
                })
                .into_any_element(),
        )
    }

    pub(super) fn sp_playlist_card(
        id: &str,
        card: f32,
        theme: &Theme,
        this: WeakEntity<Self>,
    ) -> AnyElement {
        let playlist = catalog().read().ok().and_then(|c| c.playlist(id).cloned());
        let Some(playlist) = playlist else {
            return div().into_any_element();
        };
        let open_id = id.to_owned();
        div()
            .id(SharedString::from(format!("sp-pl-{id}")))
            .w(px(card))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .cursor_pointer()
            .child(cover(
                cover_of(playlist.image.as_deref()).as_deref(),
                Some(card),
                18.,
                theme,
            ))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(playlist.name.clone()),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .truncate()
                    .child(
                        catalog()
                            .read()
                            .map(|c| c.owner_name(&playlist.owner))
                            .unwrap_or_default(),
                    ),
            )
            .on_click({
                let this = this.clone();
                move |_, _, cx| {
                    let id = open_id.clone();
                    let _ = this.update(cx, |this, cx| this.go(Page::SpPlaylist(id), cx));
                }
            })
            .on_mouse_up(MouseButton::Right, {
                let this = this.clone();
                let id = id.to_owned();
                move |event: &gpui::MouseUpEvent, _, cx| {
                    let position = event.position;
                    let id = id.clone();
                    let _ = this.update(cx, |this, cx| this.sp_playlist_menu(id, position, cx));
                }
            })
            .when(playlist.editable, |d| {
                let id = id.to_owned();
                d.drag_over::<TracksDrag>({
                    let accent = theme.accent_soft;
                    move |style, _, _, _| style.bg(accent).rounded(px(10.))
                })
                .on_drop(move |drag: &TracksDrag, _, cx| {
                    let paths = drag.paths.clone();
                    let id = id.clone();
                    let _ =
                        this.update(cx, |this, cx| this.add_to_spotify_playlist(&id, paths, cx));
                })
            })
            .into_any_element()
    }
}
