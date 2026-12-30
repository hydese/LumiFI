//! The sidebar's Spotify part and the computer's folder tree: pinned playlists (pinned from
//! their menu, reordered by dragging), the "Playlist Spotify" page with every playlist grouped
//! by Spotify folder, and one automatic playlist per library folder and subfolder.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::zoom::px;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, Point,
    Styled, Window, div, prelude::*,
};

use super::parts::{MenuItem, thousands};
use super::{CONTENT_PAD, LibraryWindow, Page};
use crate::library::LibraryData;
use crate::spotify::catalog;
use crate::theme::Theme;

/// Subfolders that hold music, worked out once per library change.
#[derive(Default)]
pub(super) struct FolderTree {
    data: Option<Arc<LibraryData>>,
    /// Folder → its subfolders that hold music, sorted.
    children: HashMap<PathBuf, Vec<PathBuf>>,
}

impl FolderTree {
    fn rebuild(&mut self, data: &Arc<LibraryData>, roots: &[PathBuf]) {
        let mut dirs: BTreeSet<PathBuf> = BTreeSet::new();
        for track in &data.tracks {
            let Some(root) = roots.iter().find(|r| track.path.starts_with(r)) else {
                continue;
            };
            let mut dir = track.path.parent();
            while let Some(d) = dir {
                if d == root.as_path() || !d.starts_with(root) {
                    break;
                }
                if !dirs.insert(d.to_path_buf()) {
                    break;
                }
                dir = d.parent();
            }
        }
        let mut children: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        for dir in dirs {
            if let Some(parent) = dir.parent() {
                children.entry(parent.to_path_buf()).or_default().push(dir);
            }
        }
        self.children = children;
        self.data = Some(data.clone());
    }
}

impl LibraryWindow {
    /// The folder rows of the sidebar: (folder, depth, has subfolders, open).
    pub(super) fn folder_rows(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(PathBuf, usize, bool, bool)> {
        let (roots, open) = {
            let value = &self.settings.read(cx).value;
            (value.folders.clone(), value.open_folders.clone())
        };
        let data = self.library.read(cx).data();
        if self
            .folder_tree
            .data
            .as_ref()
            .is_none_or(|d| !Arc::ptr_eq(d, &data))
        {
            self.folder_tree.rebuild(&data, &roots);
        }
        let mut rows = Vec::new();
        fn walk(
            tree: &FolderTree,
            open: &[PathBuf],
            folder: &Path,
            depth: usize,
            rows: &mut Vec<(PathBuf, usize, bool, bool)>,
        ) {
            let kids = tree.children.get(folder);
            let is_open = open.iter().any(|o| o == folder);
            rows.push((
                folder.to_path_buf(),
                depth,
                kids.is_some_and(|k| !k.is_empty()),
                is_open,
            ));
            if is_open && let Some(kids) = kids {
                for kid in kids {
                    walk(tree, open, kid, depth + 1, rows);
                }
            }
        }
        for root in &roots {
            walk(&self.folder_tree, &open, root, 0, &mut rows);
        }
        rows
    }

    pub(super) fn toggle_folder(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let folder = folder.to_path_buf();
        self.settings.update(cx, |s, cx| {
            s.update(cx, |v| {
                if let Some(i) = v.open_folders.iter().position(|f| *f == folder) {
                    v.open_folders.remove(i);
                } else {
                    v.open_folders.push(folder);
                }
            })
        });
    }

    pub(super) fn is_pinned(&self, id: &str, cx: &Context<Self>) -> bool {
        self.settings
            .read(cx)
            .value
            .spotify_pins
            .iter()
            .any(|p| p == id)
    }

    pub(super) fn toggle_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.settings.update(cx, |s, cx| {
            s.update(cx, |v| {
                if let Some(i) = v.spotify_pins.iter().position(|p| *p == id) {
                    v.spotify_pins.remove(i);
                } else {
                    v.spotify_pins.push(id);
                }
            })
        });
    }

    /// A pinned playlist dropped on another: it takes that one's place.
    pub(super) fn move_pin(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        if from == to {
            return;
        }
        let (from, to) = (from.to_owned(), to.to_owned());
        self.settings.update(cx, |s, cx| {
            s.update(cx, |v| {
                let Some(a) = v.spotify_pins.iter().position(|p| *p == from) else {
                    return;
                };
                let item = v.spotify_pins.remove(a);
                let b = v
                    .spotify_pins
                    .iter()
                    .position(|p| *p == to)
                    .unwrap_or(v.spotify_pins.len());
                v.spotify_pins.insert(b, item);
            })
        });
    }

    /// Right-click on a Spotify playlist (sidebar or cards).
    pub(super) fn sp_playlist_menu(
        &mut self,
        id: String,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let pinned = self.is_pinned(&id, cx);
        let playlist = catalog().read().ok().and_then(|c| c.playlist(&id).cloned());
        let editable = playlist.as_ref().is_some_and(|p| p.editable);
        let mine = playlist.as_ref().is_some_and(|p| {
            catalog()
                .read()
                .is_ok_and(|c| c.playlists.iter().any(|q| q.id == p.id))
        });
        let mut items = Vec::new();
        let play = id.clone();
        items.push(MenuItem::new(
            crate::i18n::t("Riproduci"),
            Some("play"),
            move |this, _, cx| this.play_sp_playlist(&play, false, cx),
        ));
        let shuffle = id.clone();
        items.push(MenuItem::new(
            crate::i18n::t("Casuale"),
            Some("shuffle"),
            move |this, _, cx| this.play_sp_playlist(&shuffle, true, cx),
        ));
        if mine {
            let pin = id.clone();
            items.push(
                MenuItem::new(
                    if pinned {
                        crate::i18n::t("Togli dalla barra laterale")
                    } else {
                        crate::i18n::t("Fissa nella barra laterale")
                    },
                    Some("pin"),
                    move |this, _, cx| this.toggle_pin(&pin, cx),
                )
                .separated(),
            );
        }
        if editable {
            let edit = id.clone();
            items.push(
                MenuItem::new(
                    crate::i18n::t("Modifica dettagli…"),
                    Some("edit"),
                    move |this, window, cx| this.open_sp_editor(Some(edit.clone()), window, cx),
                )
                .separated(),
            );
        }
        if mine {
            let delete = id.clone();
            items.push(
                MenuItem::new(
                    if editable {
                        crate::i18n::t("Elimina playlist")
                    } else {
                        crate::i18n::t("Togli dalla libreria")
                    },
                    Some("trash"),
                    move |this, _, cx| this.delete_sp_playlist(&delete, cx),
                )
                .danger(),
            );
        } else {
            let follow = id.clone();
            items.push(
                MenuItem::new(
                    crate::i18n::t("Salva nella libreria"),
                    Some("plus"),
                    move |this, _, cx| this.follow_sp_playlist(&follow, cx),
                )
                .separated(),
            );
        }
        self.open_menu(position, items, cx);
    }

    /// Plays a Spotify playlist from its menu or card (its tracks fetched first if needed).
    /// Plays Spotify's radio for a track: songs like it, chosen by Spotify.
    pub(super) fn start_radio(&mut self, track: String, cx: &mut Context<Self>) {
        self.spotify.update(cx, |s, cx| {
            s.notify_user_for(crate::i18n::t("Preparo la radio…").into(), 3, cx)
        });
        let job = cx.background_spawn(async move { crate::spotify::internal::radio(&track) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(id) => this.play_sp_playlist(&id, false, cx),
                Err(error) => {
                    log::warn!("spotify radio: {error:#}");
                    this.spotify.update(cx, |s, cx| {
                        s.notify_user(
                            crate::i18n::t("Spotify non ha una radio per questo brano.").into(),
                            cx,
                        )
                    });
                }
            });
        })
        .detach();
    }

    pub(super) fn play_sp_playlist(&mut self, id: &str, shuffle: bool, cx: &mut Context<Self>) {
        let tracks: Vec<PathBuf> = catalog()
            .read()
            .ok()
            .and_then(|c| c.playlist(id).map(|p| p.tracks.clone()))
            .unwrap_or_default()
            .iter()
            .map(|t| crate::spotify::track_path(t))
            .collect();
        if tracks.is_empty() {
            self.spotify.update(cx, |s, cx| s.load_playlist(id, cx));
            self.go(Page::SpPlaylist(id.to_owned()), cx);
            return;
        }
        crate::spotify::note_played(id);
        let start = if shuffle {
            super::pages::random_start(tracks.len())
        } else {
            0
        };
        self.play_paths(tracks, start, shuffle, cx);
    }

    /// "Playlist Spotify": every playlist as a card, grouped by the folders made in Spotify.
    pub(super) fn render_sp_playlists(
        &self,
        theme: &Theme,
        compact: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.spotify.read(cx).signed_in()
            && catalog().read().is_ok_and(|c| c.playlists.is_empty())
        {
            return self.render_spotify_sign_in(theme, cx);
        }
        // In the chosen order (the most recently played first, by name, or the newest first); a
        // search over the names shows them without folders.
        let filter = crate::library::fold(self.sp_filter.read(cx).text());
        let words: Vec<&str> = filter.split_whitespace().collect();
        let sort = self.settings.read(cx).value.playlist_sort.clone();
        let playlists: Vec<(String, String)> = catalog()
            .read()
            .map(|c| {
                let mut lists = c.playlists_by_recent();
                match sort.as_str() {
                    "name" => lists.sort_by_cached_key(|p| crate::library::fold(&p.name)),
                    "added" => lists.sort_by_key(|p| std::cmp::Reverse(p.added)),
                    _ => {}
                }
                lists
                    .into_iter()
                    .filter(|p| {
                        let name = crate::library::fold(&p.name);
                        words.iter().all(|w| name.contains(w))
                    })
                    .map(|p| {
                        let folder = if words.is_empty() {
                            p.folder.clone()
                        } else {
                            String::new()
                        };
                        (folder, p.id.clone())
                    })
                    .collect()
            })
            .unwrap_or_default();
        // The playlists outside folders first, then the folders in Spotify's order.
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for (folder, id) in &playlists {
            match groups.iter_mut().find(|(f, _)| f == folder) {
                Some((_, ids)) => ids.push(id.clone()),
                None => groups.push((folder.clone(), vec![id.clone()])),
            }
        }
        groups.sort_by_key(|(f, _)| !f.is_empty());
        let (columns, card) = self.grid_columns(window, compact);
        let this = cx.entity().downgrade();
        let count = playlists.len();
        // Row by row, so only the ones near the screen are drawn.
        let mut rows: Vec<AnyElement> = Vec::new();
        for (folder, ids) in groups {
            if !folder.is_empty() {
                rows.push(
                    div()
                        .px(px(CONTENT_PAD))
                        .pb(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted)
                        .child(crate::widgets::icon("folder", 14., theme.muted))
                        .child(folder)
                        .into_any_element(),
                );
            }
            rows.extend(ids.chunks(columns).map(|row| {
                div()
                    .px(px(CONTENT_PAD))
                    .pb(px(super::pages::CARD_GAP))
                    .flex()
                    .gap(px(super::pages::CARD_GAP))
                    .children(
                        row.iter()
                            .map(|id| Self::sp_playlist_card(id, card, theme, this.clone())),
                    )
                    .into_any_element()
            }));
        }
        div()
            .id("sp-playlists")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&crate::library_window::autoscroll::keyed("sp-playlists"))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(CONTENT_PAD))
                    .pt(px(26.))
                    .pb(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .font_family(crate::theme::title_font())
                            .text_size(px(34.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(crate::i18n::t("Playlist Spotify")),
                    )
                    .child(div().text_color(theme.muted).child(thousands(count)))
                    .child(div().flex_1())
                    .child({
                        let mut row = crate::widgets::segments(theme);
                        for (key, label) in [
                            ("recent", crate::i18n::t("Ascoltate di recente")),
                            ("name", crate::i18n::t("Nome")),
                            ("added", crate::i18n::t("Data di creazione")),
                        ] {
                            row = row.child(
                                crate::widgets::segment(
                                    gpui::SharedString::from(format!("sp-sort-{key}")),
                                    label,
                                    sort == key,
                                    theme,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.settings.update(cx, |s, cx| {
                                            s.update(cx, |v| v.playlist_sort = key.to_owned())
                                        });
                                    },
                                )),
                            );
                        }
                        row
                    })
                    .child(
                        div()
                            .w(px(240.))
                            .h(px(34.))
                            .px(px(14.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(17.))
                            .bg(theme.hover)
                            .child(crate::widgets::icon("search", 14., theme.muted))
                            .child(div().flex_1().min_w_0().child(self.sp_filter.clone())),
                    )
                    .child(
                        super::spotify_pages::pill(
                            "sp-new",
                            crate::i18n::t("Nuova playlist"),
                            "plus",
                            true,
                            theme,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.open_sp_editor(None, window, cx)
                            }),
                        ),
                    ),
            )
            .children(super::parts::only_near(
                "sp-playlists",
                &crate::library_window::autoscroll::keyed("sp-playlists"),
                window,
                rows,
            ))
            .into_any_element()
    }
}
