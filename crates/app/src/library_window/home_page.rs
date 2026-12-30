//! Home, where the library opens: Spotify's rows for the account (as in the Spotify app), the
//! user's Spotify playlists, albums and artists, then the computer's tracks and folders.

use crate::zoom::px;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div,
    prelude::*,
};

use super::pages::CARD_GAP;
use super::parts::{cover, play_dot};
use super::spotify_pages::cover_of;
use super::{CONTENT_PAD, LibraryWindow, Page};
use crate::spotify::{self, catalog};
use crate::theme::Theme;
use crate::widgets::OneLine as _;
use crate::widgets::icon;

/// How many tiles the recently played block shows.
const SHORTCUTS: usize = 8;

fn greeting() -> &'static str {
    use chrono::Timelike;
    let hour = chrono::Local::now().hour();
    match hour {
        5..=12 => crate::i18n::t("Buongiorno"),
        13..=17 => crate::i18n::t("Buon pomeriggio"),
        _ => crate::i18n::t("Buonasera"),
    }
}

impl LibraryWindow {
    /// A row's title, with "Mostra tutti" when there is a page with everything.
    fn shelf_title(
        &self,
        key: &str,
        title: SharedString,
        more: Option<Page>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .px(px(CONTENT_PAD))
            .pt(px(10.))
            .pb(px(12.))
            .flex()
            .items_baseline()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(crate::theme::title_font())
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .when_some(more, |d, page| {
                d.child(
                    div()
                        .id(SharedString::from(format!("home-more-{key}")))
                        .flex_none()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted)
                        .cursor_pointer()
                        .hover(|d| d.text_color(theme.text))
                        .child(crate::i18n::t("Mostra tutti"))
                        .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx))),
                )
            })
            .into_any_element()
    }

    /// The last card of "Your playlists": a big + that opens the page with all of them.
    fn all_playlists_card(&self, card: f32, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("home-all-playlists")
            .group("home-all-playlists")
            .w(px(card))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .cursor_pointer()
            .child(
                div()
                    .size(px(card))
                    .rounded(px(18.))
                    .bg(theme.hover)
                    .group_hover("home-all-playlists", |d| d.bg(theme.pressed))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("plus", (card * 0.28).min(48.), theme.text)),
            )
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .one_line()
                    .child(crate::i18n::t("Tutte le playlist")),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go(Page::SpPlaylists, cx)))
            .into_any_element()
    }

    /// One row of cards; past the right edge it slides sideways.
    fn shelf(
        key: &str,
        cards: Vec<AnyElement>,
        card: f32,
        this: WeakEntity<Self>,
        theme: &Theme,
    ) -> AnyElement {
        div()
            .pb(px(26.))
            .child(super::parts::carousel(
                &format!("home-{key}"),
                CONTENT_PAD,
                card,
                this,
                theme,
                cards,
            ))
            .into_any_element()
    }

    /// The card for something on Spotify's Home, whatever it is.
    fn home_card(
        uri: &str,
        card: f32,
        theme: &Theme,
        this: WeakEntity<Self>,
    ) -> Option<AnyElement> {
        let mut parts = uri.splitn(3, ':').skip(1);
        let (kind, id) = (parts.next()?, parts.next()?);
        let known = |c: &spotify::catalog::Catalog| match kind {
            "album" => c.album(id).is_some(),
            "artist" => c.artist(id).is_some(),
            "playlist" => c.playlist(id).is_some(),
            "track" => c.tracks.contains_key(id),
            _ => false,
        };
        if !catalog().read().is_ok_and(|c| known(&c)) {
            return None;
        }
        Some(match kind {
            "album" => Self::sp_album_card(id, card, theme, this),
            "artist" => Self::sp_artist_card(id, card, theme, this),
            "playlist" => Self::sp_playlist_card(id, card, theme, this),
            _ => Self::sp_track_card(id, card, theme, this),
        })
    }

    fn sp_track_card(id: &str, card: f32, theme: &Theme, this: WeakEntity<Self>) -> AnyElement {
        let track = catalog()
            .read()
            .ok()
            .and_then(|c| c.tracks.get(id).cloned());
        let Some(track) = track else {
            return div().into_any_element();
        };
        let group = SharedString::from(format!("sp-track-card-{id}"));
        let path = spotify::track_path(id);
        let album = track.album_id.clone();
        let open = this.clone();
        div()
            .id(group.clone())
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
                        cover_of(track.image.as_deref()).as_deref(),
                        Some(card),
                        18.,
                        theme,
                    ))
                    .child(
                        div()
                            .absolute()
                            .right(px(8.))
                            .bottom(px(8.))
                            .opacity(0.)
                            .group_hover(group, |s| s.opacity(1.))
                            .child(play_dot(36., theme)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .one_line()
                            .child(track.title.clone()),
                    )
                    .child(match crate::spotify::artists_of(&path) {
                        Some(artists) => super::parts::artist_links(
                            &SharedString::from(format!("sp-track-{id}")),
                            artists,
                            this.clone(),
                            theme,
                        )
                        .into_any_element(),
                        None => div()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .one_line()
                            .child(track.artists.join(", "))
                            .into_any_element(),
                    }),
            )
            .on_click(move |_, _, cx| {
                let path = path.clone();
                let _ = this.update(cx, |this, cx| this.play_from(vec![path], 0, cx));
            })
            .on_mouse_up(MouseButton::Right, move |_, _, cx| {
                if album.is_empty() {
                    return;
                }
                let album = album.clone();
                let _ = open.update(cx, |this, cx| this.go(Page::SpAlbum(album), cx));
            })
            .into_any_element()
    }

    /// The recently played tiles at the top, two rows as in the Spotify app.
    fn shortcuts(
        &self,
        items: &[String],
        width: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tiles: Vec<(String, String, Option<String>)> = {
            let c = catalog().read().ok()?;
            let liked = (
                "spotify:collection".to_owned(),
                crate::i18n::t("Brani che ti piacciono").to_owned(),
                None,
            );
            let mut tiles: Vec<_> = items
                .iter()
                .filter_map(|uri| {
                    let mut parts = uri.splitn(3, ':').skip(1);
                    let (kind, id) = (parts.next()?, parts.next()?);
                    match kind {
                        "album" => c
                            .album(id)
                            .map(|a| (uri.clone(), a.name.clone(), a.image.clone())),
                        "artist" => c
                            .artist(id)
                            .map(|a| (uri.clone(), a.name.clone(), a.image.clone())),
                        "playlist" => c
                            .playlist(id)
                            .map(|p| (uri.clone(), p.name.clone(), p.image.clone())),
                        "collection" => Some(liked.clone()),
                        _ => None,
                    }
                })
                .take(SHORTCUTS)
                .collect();
            if tiles.is_empty() {
                return None;
            }
            if !tiles.iter().any(|t| t.0 == "spotify:collection") && tiles.len() < SHORTCUTS {
                tiles.insert(0, liked);
            }
            tiles
        };
        let columns = if width > 900. { 4 } else { 2 };
        let tile_w = (width - 10. * (columns as f32 - 1.)) / columns as f32;
        let this = cx.entity().downgrade();
        let rows = tiles.chunks(columns).map(|row| {
            div()
                .flex()
                .gap(px(10.))
                .children(row.iter().map(|(uri, name, image)| {
                    let uri = uri.clone();
                    let open = this.clone();
                    let is_liked = uri == "spotify:collection";
                    div()
                        .id(SharedString::from(format!("home-tile-{uri}")))
                        .w(px(tile_w))
                        .h(px(56.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .rounded(px(14.))
                        .overflow_hidden()
                        .bg(theme.hover)
                        .hover(|d| d.bg(theme.pressed))
                        .cursor_pointer()
                        .map(|d| {
                            if is_liked {
                                d.child(
                                    div()
                                        .size(px(56.))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(14.))
                                        .bg(theme.accent)
                                        .child(icon("heart-filled", 20., theme.on_accent)),
                                )
                            } else {
                                d.child(cover(
                                    cover_of(image.as_deref()).as_deref(),
                                    Some(56.),
                                    14.,
                                    theme,
                                ))
                            }
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .pr(px(10.))
                                .one_line()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .child(name.clone()),
                        )
                        .on_click(move |_, _, cx| {
                            let uri = uri.clone();
                            let _ = open.update(cx, |this, cx| this.open_uri(&uri, cx));
                        })
                }))
        });
        Some(
            div()
                .px(px(CONTENT_PAD))
                .pb(px(26.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .children(rows)
                .into_any_element(),
        )
    }

    /// Opens what a Spotify address names.
    pub(super) fn open_uri(&mut self, uri: &str, cx: &mut Context<Self>) {
        let mut parts = uri.splitn(3, ':').skip(1);
        let (Some(kind), id) = (parts.next(), parts.next().unwrap_or_default().to_owned()) else {
            return;
        };
        match kind {
            "album" => {
                self.spotify.update(cx, |s, cx| s.load_album(&id, cx));
                self.go(Page::SpAlbum(id), cx)
            }
            "artist" => {
                self.spotify.update(cx, |s, cx| s.load_artist(&id, cx));
                self.go(Page::SpArtist(id), cx)
            }
            "playlist" => {
                self.spotify.update(cx, |s, cx| s.load_playlist(&id, cx));
                self.go(Page::SpPlaylist(id), cx)
            }
            "collection" => self.go(Page::SpLiked, cx),
            "track" => self.play_from(vec![spotify::track_path(&id)], 0, cx),
            _ => {}
        }
    }

    pub(super) fn render_home(
        &mut self,
        theme: &Theme,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (columns, card) = self.grid_columns(window, compact);
        let width = card * columns as f32 + CARD_GAP * (columns as f32 - 1.);
        let this = cx.entity().downgrade();
        let signed_in = self.spotify.read(cx).signed_in();
        let (home, playlists, albums, artists) = catalog()
            .read()
            .map(|c| {
                (
                    c.home.clone(),
                    c.playlists_by_recent()
                        .into_iter()
                        .map(|p| p.id.clone())
                        .collect::<Vec<_>>(),
                    c.saved_albums.clone(),
                    c.followed.clone(),
                )
            })
            .unwrap_or_default();
        let has_spotify = signed_in || !playlists.is_empty();
        let mut blocks: Vec<AnyElement> = Vec::new();
        blocks.push(
            div()
                .px(px(CONTENT_PAD))
                .pt(px(22.))
                .pb(px(18.))
                .font_family(crate::theme::title_font())
                .text_size(px(34.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .child({
                    // "Buonasera, Leo": the first name on the Spotify account.
                    let name = catalog()
                        .read()
                        .ok()
                        .and_then(|c| c.user.as_ref().map(|u| u.name.clone()))
                        .and_then(|n| n.split_whitespace().next().map(str::to_owned))
                        .filter(|n| !n.is_empty() && n.chars().count() <= 20);
                    match name {
                        Some(name) => crate::tr!(
                            "{}, {name}",
                            "{}, {name}",
                            "{}, {name}",
                            "{}, {name}",
                            "{}, {name}",
                            "{}, {name}",
                            greeting()
                        ),
                        None => greeting().to_owned(),
                    }
                })
                .into_any_element(),
        );
        if !has_spotify {
            blocks.push(
                div()
                    .h(px(380.))
                    .flex()
                    .child(self.render_spotify_sign_in(theme, cx))
                    .into_any_element(),
            );
        }
        // The computer: all its tracks and its folders, as tiles.
        // Only with folders added from the computer: third, after what was played lately.
        let mut pc_blocks: Vec<AnyElement> = Vec::new();
        let data = self.library.read(cx).data();
        let folders: Vec<std::path::PathBuf> = self.settings.read(cx).value.folders.to_vec();
        if !data.tracks.is_empty() && !folders.is_empty() {
            let mut tiles: Vec<(SharedString, SharedString, &'static str, Page)> = vec![(
                crate::i18n::t("Tutti i brani").into(),
                crate::tr!(
                    "{} brani",
                    "{} songs",
                    "{} músicas",
                    "{} titres",
                    "{} Songs",
                    "{} canciones",
                    super::thousands(data.tracks.len())
                )
                .into(),
                "note",
                Page::Tracks,
            )];
            for folder in folders {
                tiles.push((
                    super::pages::folder_name(&folder).into(),
                    crate::i18n::t("Cartella").into(),
                    "folder",
                    Page::Folder(folder),
                ));
            }
            let per_row = if width > 900. { 4 } else { 2 };
            let tile_w = (width - 10. * (per_row as f32 - 1.)) / per_row as f32;
            pc_blocks.push(self.shelf_title(
                "pc",
                crate::i18n::t("Dal computer").into(),
                None,
                theme,
                cx,
            ));
            pc_blocks.push(
                div()
                    .px(px(CONTENT_PAD))
                    .pb(px(26.))
                    .flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .children(tiles.into_iter().enumerate().map(
                        |(i, (name, sub, icon_name, page))| {
                            div()
                                .id(("home-pc", i))
                                .w(px(tile_w))
                                .h(px(56.))
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .pr(px(10.))
                                .rounded(px(14.))
                                .overflow_hidden()
                                .bg(theme.hover)
                                .hover(|d| d.bg(theme.pressed))
                                .cursor_pointer()
                                .child(
                                    div()
                                        .size(px(56.))
                                        .flex_none()
                                        .rounded(px(14.))
                                        .bg(theme.pressed)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon(icon_name, 20., theme.muted)),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .font_weight(FontWeight::BOLD)
                                                .truncate()
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(theme.muted)
                                                .child(sub),
                                        ),
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.go(page.clone(), cx)
                                }))
                        },
                    ))
                    .into_any_element(),
            );
        }
        // Spotify's rows. What was played lately first, then the user's playlists (LumiFi's own
        // row, in place of Spotify's), the computer, and the rest of Spotify's.
        const FIRST: [&str; 2] = ["Ascoltati di recente", "Continua ad ascoltare"];
        let mut rows: Vec<(String, Vec<AnyElement>)> = Vec::new();
        for (i, shelf) in home.iter().enumerate() {
            if shelf.shortcuts {
                if let Some(tiles) = self.shortcuts(&shelf.items, width, theme, cx) {
                    blocks.push(tiles);
                }
                continue;
            }
            // A Home saved before the rows had a key has Italian titles.
            let key = if shelf.key.is_empty() {
                &shelf.title
            } else {
                &shelf.key
            };
            if key == "Le tue playlist" {
                continue;
            }
            let cards: Vec<AnyElement> = shelf
                .items
                .iter()
                .filter_map(|uri| Self::home_card(uri, card, theme, this.clone()))
                .collect();
            if cards.is_empty() || shelf.title.is_empty() {
                continue;
            }
            // Two names that read alike: the second one says what it is.
            let shown: SharedString = if key == "Continua ad ascoltare" {
                crate::i18n::t("Ci torni spesso").into()
            } else {
                shelf.title.clone().into()
            };
            rows.push((
                key.clone(),
                vec![
                    self.shelf_title(&format!("sp-{i}"), shown, None, theme, cx),
                    Self::shelf(&format!("sp-{i}"), cards, card, this.clone(), theme),
                ],
            ));
        }
        for title in FIRST {
            if let Some(at) = rows.iter().position(|(t, _)| t == title) {
                blocks.extend(rows.remove(at).1);
            }
        }
        // The user's playlists: the latest played, and a card for all of them.
        if !playlists.is_empty() {
            let mut cards: Vec<AnyElement> = playlists
                .iter()
                .take(12)
                .map(|id| Self::sp_playlist_card(id, card, theme, this.clone()))
                .collect();
            cards.push(self.all_playlists_card(card, theme, cx));
            blocks.push(self.shelf_title(
                "pl",
                crate::i18n::t("Le tue playlist").into(),
                Some(Page::SpPlaylists),
                theme,
                cx,
            ));
            blocks.push(Self::shelf("pl", cards, card, this.clone(), theme));
        }
        blocks.extend(pc_blocks);
        blocks.extend(rows.into_iter().flat_map(|(_, row)| row));
        if has_spotify && home.is_empty() && self.spotify.read(cx).syncing {
            blocks.push(
                div()
                    .px(px(CONTENT_PAD))
                    .pb(px(26.))
                    .text_color(theme.muted)
                    .child(crate::i18n::t("Carico la tua Home di Spotify…"))
                    .into_any_element(),
            );
        }
        // The user's own things on Spotify.
        let own = |key: &str,
                   title: &str,
                   ids: &[String],
                   more: Page,
                   kind: &str,
                   blocks: &mut Vec<AnyElement>,
                   this_: &mut Self,
                   cx: &mut Context<Self>| {
            if ids.is_empty() {
                return;
            }
            let cards: Vec<AnyElement> = ids
                .iter()
                .take(20)
                .map(|id| match kind {
                    "playlist" => Self::sp_playlist_card(id, card, theme, this.clone()),
                    "album" => Self::sp_album_card(id, card, theme, this.clone()),
                    _ => Self::sp_artist_card(id, card, theme, this.clone()),
                })
                .collect();
            blocks.push(this_.shelf_title(key, title.to_owned().into(), Some(more), theme, cx));
            blocks.push(Self::shelf(key, cards, card, this.clone(), theme));
        };
        own(
            "al",
            crate::i18n::t("I tuoi album"),
            &albums,
            Page::SpAlbums,
            "album",
            &mut blocks,
            self,
            cx,
        );
        own(
            "ar",
            crate::i18n::t("Artisti che segui"),
            &artists,
            Page::SpArtists,
            "artist",
            &mut blocks,
            self,
            cx,
        );
        div()
            .id("home")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&crate::library_window::autoscroll::shown(&self.home_scroll))
            .flex()
            .flex_col()
            .children(super::parts::only_near(
                "home",
                &self.home_scroll,
                window,
                blocks,
            ))
            .into_any_element()
    }
}
