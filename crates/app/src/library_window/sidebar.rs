//! The sidebar, as in the "Copertina" design: words rather than boxes, no lines. Home, liked
//! songs and search; "Playlist Spotify", the card that holds every playlist; the playlists pinned
//! by hand, with their covers; the computer's tracks and folders.

use std::path::PathBuf;

use crate::zoom::px;
use gpui::{
    ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseUpEvent,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*,
};

use super::parts::{self, plain_bar};
use super::{LibraryWindow, Page, SIDEBAR_COMPACT, SIDEBAR_WIDTH, pages, thousands};
use crate::queue_drag::{PinDrag, TracksDrag};
use crate::theme::Theme;
use crate::widgets::icon;

impl LibraryWindow {
    pub(super) fn render_sidebar(
        &self,
        theme: &Theme,
        compact: bool,
        folder_rows: Vec<(PathBuf, usize, bool, bool)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let _ = window;
        let label = |text: &'static str| {
            div()
                .px(px(12.))
                .pt(px(18.))
                .pb(px(4.))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.faint)
                .child(text)
        };
        let pins_order = self.settings.read(cx).value.spotify_pins.clone();
        let current = match &self.page {
            Page::SpAlbum(_)
            | Page::SpAlbums
            | Page::SpArtist(_)
            | Page::SpArtists
            | Page::SpUser(_)
            | Page::SpPeople(..) => Page::Home,
            Page::SpPlaylist(id) if !pins_order.contains(id) => Page::SpPlaylists,
            page => page.clone(),
        };
        // A word to click; in the narrow window, its icon.
        let item = |id: &'static str, icon_name: &'static str, text: &'static str, page: Page| {
            let active = current == page;
            div()
                .id(id)
                .h(px(36.))
                .px(px(12.))
                .flex()
                .items_center()
                .when(compact, |d| d.justify_center())
                .gap(px(10.))
                .rounded(px(12.))
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(theme.pressed)
                        .text_color(theme.text)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |d| {
                    d.text_color(theme.muted)
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|d| d.bg(theme.hover).text_color(theme.text))
                })
                .when(compact, |d| {
                    d.child(icon(
                        icon_name,
                        17.,
                        if active { theme.text } else { theme.muted },
                    ))
                })
                .when(!compact, |d| {
                    d.child(div().min_w_0().truncate().child(text))
                })
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.go_root(page.clone(), cx)),
                )
        };

        // Spotify.
        let sp_status = self.spotify.read(cx).status.clone();
        let (all_lists, folders, mosaic, pins) = crate::spotify::catalog()
            .read()
            .map(|c| {
                let cover = |p: &crate::spotify::catalog::SpPlaylist| {
                    p.image
                        .as_deref()
                        .and_then(crate::spotify::covers::cover_path)
                };
                let mut folders: Vec<&str> = c
                    .playlists
                    .iter()
                    .map(|p| p.folder.as_str())
                    .filter(|f| !f.is_empty())
                    .collect();
                folders.sort_unstable();
                folders.dedup();
                let mosaic: Vec<Option<PathBuf>> = c
                    .playlists_by_recent()
                    .into_iter()
                    .take(4)
                    .map(cover)
                    .collect();
                let pins: Vec<(String, String, Option<PathBuf>)> = pins_order
                    .iter()
                    .filter_map(|id| c.playlist(id))
                    .map(|p| (p.id.clone(), p.name.clone(), cover(p)))
                    .collect();
                (c.playlists.len(), folders.len(), mosaic, pins)
            })
            .unwrap_or_default();
        let sp_known = sp_status == crate::spotify::Status::SignedIn
            || sp_status == crate::spotify::Status::Connecting
            || all_lists > 0;

        let top = div()
            .flex()
            .flex_col()
            .gap(px(1.))
            // Home stands out: bigger, with its house.
            .child({
                let active = current == Page::Home;
                let colour = if active { theme.text } else { theme.muted };
                div()
                    .id("nav-home")
                    .h(px(46.))
                    .mb(px(4.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .when(compact, |d| d.justify_center())
                    .gap(px(12.))
                    .rounded(px(14.))
                    .cursor_pointer()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(colour)
                    .when(active, |d| d.bg(theme.pressed))
                    .when(!active, |d| {
                        d.hover(|d| d.bg(theme.hover).text_color(theme.text))
                    })
                    .child(icon("home", 21., colour))
                    .when(!compact, |d| {
                        d.child(div().min_w_0().truncate().child(crate::i18n::t("Home")))
                    })
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.go_root(Page::Home, cx)),
                    )
            })
            .when(sp_known, |d| {
                d.child(item(
                    "nav-sp-liked",
                    "heart",
                    crate::i18n::t("Brani che ti piacciono"),
                    Page::SpLiked,
                ))
            })
            .when(!sp_known && !compact, |d| {
                d.child(
                    div()
                        .id("sp-connect")
                        .mt(px(14.))
                        .p(px(12.))
                        .rounded(px(14.))
                        .bg(theme.hover)
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(theme.muted)
                        .cursor_pointer()
                        .hover(|d| d.bg(theme.pressed))
                        .child(match &sp_status {
                            crate::spotify::Status::SigningIn => crate::spotify::core::phase(),
                            crate::spotify::Status::Failed(error) => {
                                crate::tr!(
                                    "Spotify non è collegato: {error}",
                                    "Spotify isn't connected: {error}",
                                    "O Spotify não está conectado: {error}",
                                    "Spotify n'est pas connecté : {error}",
                                    "Spotify ist nicht verbunden: {error}",
                                    "Spotify no está conectado: {error}"
                                )
                            }
                            _ => crate::i18n::t(
                                "Accedi con Spotify Premium: le tue playlist compaiono qui.",
                            )
                            .to_owned(),
                        })
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.go_root(Page::SpLiked, cx)
                        })),
                )
            });

        // "Playlist Spotify": the card over all the playlists, a little brighter than the rest.
        let folder_active = current == Page::SpPlaylists;
        let mosaic_size = if compact { 34. } else { 38. };
        let tile = (mosaic_size - 2.) / 2.;
        let mosaic_view = div()
            .size(px(mosaic_size))
            .flex_none()
            .rounded(px(9.))
            .overflow_hidden()
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .children((0..4).map(|i| {
                // Each tile takes its outer corner, on the image too: the frame alone does not
                // clip images.
                fn corner<E: Styled>(e: E, i: usize) -> E {
                    let r = px(9.);
                    match i {
                        0 => e.rounded_tl(r),
                        1 => e.rounded_tr(r),
                        2 => e.rounded_bl(r),
                        _ => e.rounded_br(r),
                    }
                }
                let tile_box = corner(div().size(px(tile)).flex_none().bg(theme.surface), i);
                match mosaic.get(i).cloned().flatten() {
                    Some(path) => tile_box
                        .child(corner(
                            gpui::img(path)
                                .size_full()
                                .object_fit(gpui::ObjectFit::Cover),
                            i,
                        ))
                        .into_any_element(),
                    None => tile_box.into_any_element(),
                }
            }));
        let super_folder = div()
            .id("nav-sp-playlists")
            .mt(px(16.))
            .p(px(if compact { 5. } else { 9. }))
            .flex()
            .items_center()
            .when(compact, |d| d.justify_center())
            .gap(px(11.))
            .rounded(px(16.))
            .cursor_pointer()
            .bg(if folder_active {
                theme.pressed
            } else {
                theme.hover
            })
            .hover(|d| d.bg(theme.pressed))
            .child(mosaic_view)
            .when(!compact, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .child(crate::i18n::t("Playlist Spotify")),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.muted)
                                .truncate()
                                .child(match folders {
                                    0 => {
                                        crate::tr!(
                                            "{all_lists} playlist",
                                            "{all_lists} playlists",
                                            "{all_lists} playlists",
                                            "{all_lists} playlists",
                                            "{all_lists} Playlists",
                                            "{all_lists} playlists"
                                        )
                                    }
                                    1 => crate::tr!(
                                        "{all_lists} playlist · 1 cartella",
                                        "{all_lists} playlists · 1 folder",
                                        "{all_lists} playlists · 1 pasta",
                                        "{all_lists} playlists · 1 dossier",
                                        "{all_lists} Playlists · 1 Ordner",
                                        "{all_lists} playlists · 1 carpeta"
                                    ),
                                    n => crate::tr!(
                                        "{all_lists} playlist · {n} cartelle",
                                        "{all_lists} playlists · {n} folders",
                                        "{all_lists} playlists · {n} pastas",
                                        "{all_lists} playlists · {n} dossiers",
                                        "{all_lists} Playlists · {n} Ordner",
                                        "{all_lists} playlists · {n} carpetas"
                                    ),
                                }),
                        ),
                )
                .child(icon("chevron-right", 13., theme.muted))
            })
            .on_click(
                cx.listener(|this, _: &ClickEvent, _, cx| this.go_root(Page::SpPlaylists, cx)),
            );

        let accent = theme.accent;
        let accent_soft = theme.accent_soft;
        let this_weak = cx.entity().downgrade();
        let pinned = pins.into_iter().map(|(id, name, picture)| {
            let page = Page::SpPlaylist(id.clone());
            let active = current == page;
            let menu_id = id.clone();
            let drop_id = id.clone();
            let this = this_weak.clone();
            let drop_tracks = this_weak.clone();
            let tracks_target = id.clone();
            div()
                .id(SharedString::from(format!("nav-sp-{id}")))
                .h(px(44.))
                .px(px(8.))
                .flex()
                .items_center()
                .when(compact, |d| d.justify_center())
                .gap(px(10.))
                .rounded(px(12.))
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(theme.pressed)
                        .text_color(theme.text)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |d| {
                    d.text_color(theme.muted)
                        .hover(|d| d.bg(theme.hover).text_color(theme.text))
                })
                .child(parts::cover(picture.as_deref(), Some(32.), 8., theme))
                .when(!compact, |d| {
                    d.child(div().min_w_0().truncate().child(name.clone()))
                })
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.go_root(page.clone(), cx)),
                )
                .on_drag(
                    PinDrag {
                        id: id.clone(),
                        title: name.clone().into(),
                    },
                    |drag, _, _, cx| cx.new(|_| drag.clone()),
                )
                .drag_over::<PinDrag>(move |style, _, _, _| style.border_t_2().border_color(accent))
                .on_drop(move |drag: &PinDrag, _, cx| {
                    let (from, to) = (drag.id.clone(), drop_id.clone());
                    let _ = this.update(cx, |this, cx| this.move_pin(&from, &to, cx));
                })
                .drag_over::<TracksDrag>(move |style, _, _, _| style.bg(accent_soft))
                .on_drop(move |drag: &TracksDrag, _, cx| {
                    let paths = drag.paths.clone();
                    let target = tracks_target.clone();
                    let _ = drop_tracks.update(cx, |this, cx| {
                        this.add_to_spotify_playlist(&target, paths, cx)
                    });
                })
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                        this.sp_playlist_menu(menu_id.clone(), event.position, cx)
                    }),
                )
        });
        let pinned: Vec<_> = pinned.collect();
        let no_pins = pinned.is_empty();
        let sp_section = div().flex().flex_col().gap(px(1.)).when(sp_known, |d| {
            d.child(super_folder)
                .when(!compact && !no_pins, |d| d.child(label(crate::i18n::t("FISSATE"))))
                .children(pinned)
                .when(!compact && no_pins, |d| {
                    d.child(
                        div()
                            .px(px(12.))
                            .pt(px(10.))
                            .text_size(px(11.5))
                            .line_height(px(16.))
                            .text_color(theme.faint)
                            .child(crate::i18n::t("Fissa qui le playlist che usi di più: tasto destro › Fissa nella barra laterale.")),
                    )
                })
        });

        // The computer: its tracks and its folders (with the subfolders).
        let library = self.library.read(cx);
        let data = library.data();
        let scan = library.scan_progress();
        let track_count = data.tracks.len();
        let tracks_active = current == Page::Tracks;
        let computer = div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .when(!compact, |d| d.child(label(crate::i18n::t("SUL COMPUTER"))))
            .child(
                div()
                    .id("nav-tracks")
                    .h(px(36.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .when(compact, |d| d.justify_center())
                    .gap(px(10.))
                    .rounded(px(12.))
                    .cursor_pointer()
                    .when(tracks_active, |d| {
                        d.bg(theme.pressed)
                            .text_color(theme.text)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!tracks_active, |d| {
                        d.text_color(theme.muted)
                            .font_weight(FontWeight::MEDIUM)
                            .hover(|d| d.bg(theme.hover).text_color(theme.text))
                    })
                    .when(compact, |d| d.child(icon("note", 17., theme.muted)))
                    .when(!compact, |d| {
                        d.child(div().flex_1().child(crate::i18n::t("Brani")))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.faint)
                                    .child(thousands(track_count)),
                            )
                    })
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.go_root(Page::Tracks, cx)),
                    ),
            )
            .children(
                folder_rows
                    .into_iter()
                    .map(|(folder, depth, has_children, open)| {
                        let name = pages::folder_name(&folder);
                        let toggle = folder.clone();
                        let page = Page::Folder(folder.clone());
                        let active = current == page;
                        div()
                            .id(gpui::ElementId::Name(
                                format!("nav-folder-{}", folder.display()).into(),
                            ))
                            .h(px(34.))
                            .pl(px(if compact {
                                12.
                            } else {
                                6. + 14. * depth as f32
                            }))
                            .pr(px(12.))
                            .flex()
                            .items_center()
                            .when(compact, |d| d.justify_center())
                            .gap(px(6.))
                            .rounded(px(12.))
                            .cursor_pointer()
                            .when(active, |d| {
                                d.bg(theme.pressed)
                                    .text_color(theme.text)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!active, |d| {
                                d.text_color(theme.muted)
                                    .hover(|d| d.bg(theme.hover).text_color(theme.text))
                            })
                            .when(!compact, |d| {
                                d.child(
                                    div()
                                        .id(gpui::ElementId::Name(
                                            format!("fold-{}", folder.display()).into(),
                                        ))
                                        .size(px(18.))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(5.))
                                        .when(has_children, |d| {
                                            d.hover(|d| d.bg(theme.hover))
                                                .child(icon(
                                                    if open {
                                                        "chevron-down"
                                                    } else {
                                                        "chevron-right"
                                                    },
                                                    12.,
                                                    theme.faint,
                                                ))
                                                .on_click(cx.listener(
                                                    move |this, _: &ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        this.toggle_folder(&toggle, cx)
                                                    },
                                                ))
                                        }),
                                )
                            })
                            .when(compact, |d| d.child(icon("folder", 16., theme.muted)))
                            .when(!compact, |d| {
                                d.child(
                                    div()
                                        .size(px(9.))
                                        .mr(px(4.))
                                        .flex_none()
                                        .rounded_full()
                                        .bg(folder_color(&folder)),
                                )
                                .child(div().min_w_0().truncate().child(name))
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.go_root(page.clone(), cx)
                            }))
                    }),
            )
            .child(
                div()
                    .id("nav-add-folder")
                    .h(px(34.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .when(compact, |d| d.justify_center())
                    .gap(px(8.))
                    .rounded(px(12.))
                    .cursor_pointer()
                    .text_color(theme.faint)
                    .hover(|d| d.bg(theme.hover).text_color(theme.text))
                    .child(icon("plus", 14., theme.muted))
                    .when(!compact, |d| {
                        d.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(crate::i18n::t("Aggiungi cartella")),
                        )
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_folder(cx))),
            );

        div()
            .id("sidebar")
            .w(px(if compact {
                SIDEBAR_COMPACT
            } else {
                SIDEBAR_WIDTH
            }))
            .h_full()
            .flex_none()
            .pl(px(12.))
            .pr(px(6.))
            .pt(px(4.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&crate::library_window::autoscroll::keyed("sidebar"))
            .child(top)
            .child(sp_section)
            .child(computer)
            .child(div().flex_1().min_h(px(16.)))
            .when_some(scan.filter(|_| !compact), |d, (read, found)| {
                d.child(
                    div()
                        .px(px(12.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .text_size(px(11.5))
                        .text_color(theme.muted)
                        .child(if found == 0 {
                            crate::i18n::t("Cerco la musica…").to_string()
                        } else {
                            crate::tr!(
                                "Leggo la libreria: {read} di {found}",
                                "Reading the library: {read} of {found}",
                                "Lendo a biblioteca: {read} de {found}",
                                "Lecture de la bibliothèque : {read} sur {found}",
                                "Bibliothek wird gelesen: {read} von {found}",
                                "Leyendo la biblioteca: {read} de {found}"
                            )
                        })
                        .child(plain_bar(
                            if found == 0 {
                                0.0
                            } else {
                                read as f32 / found as f32
                            },
                            3.,
                            theme,
                        )),
                )
            })
    }
}

/// A colour of the family palette for a folder, always the same for the same folder.
fn folder_color(folder: &std::path::Path) -> gpui::Rgba {
    let sum = folder
        .to_string_lossy()
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    let colors = &crate::themes::FAMILY;
    gpui::rgb(colors[sum as usize % colors.len()].fill)
}
