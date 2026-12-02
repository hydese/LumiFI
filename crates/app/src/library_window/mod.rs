//! The library, where LumiFi opens, as in the approved design: a header that is also the window's
//! title bar (logo, search, mini player, settings, window buttons), the sidebar, the pages, an
//! optional queue on the right, and a Spotify-style player bar along the bottom.

mod devices_menu;
mod home_page;
mod overlays;
mod pages;
pub(crate) mod parts;
mod queue_panel;
mod sp_editor;
mod spotify_nav;
mod spotify_pages;

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{
    App, ClickEvent, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseUpEvent, ObjectFit, ParentElement, Pixels, Point, Render,
    ScrollHandle, ScrollWheelEvent, SharedString, StatefulInteractiveElement, Styled, StyledImage,
    UniformListScrollHandle, Window, div, img, prelude::*, px,
};
use lumifi_engine::format_time;

use crate::actions::*;
use crate::library::{Library, library};
use crate::lyrics::{LyricsModel, lyrics};
use crate::platform;
use crate::playback::{Playback, playback};
use crate::playlists::{FAVORITES, Playlists, playlists};
use crate::queue::Repeat;
use crate::queue_drag::{PinDrag, TracksDrag};
use crate::settings::{SettingsModel, settings};
use crate::settings_page::{BackToLibrary, Section, SettingsPage};
use crate::text_input::{InputEvent, TextInput};
use crate::theme::Theme;
use crate::updates::{Updates, updates};
use crate::widgets::{SlideEvent, icon, logo, slider};
use parts::{Menu, MenuItem, knob_bar, plain_bar, thousands};

const HEADER_HEIGHT: f32 = 52.0;
const SIDEBAR_WIDTH: f32 = 232.0;
/// Below this window width the sidebar shows icons only and the album column goes away.
const COMPACT_WIDTH: f32 = 960.0;
const SIDEBAR_COMPACT: f32 = 64.0;
const CONTENT_PAD: f32 = 28.0;
const PLAYER_BAR_HEIGHT: f32 = 76.0;

/// A section of the search results shown in full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMore {
    Tracks,
    Artists,
    Collections,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Albums,
    Album(usize),
    Artists,
    Artist(usize),
    Tracks,
    Playlist(String),
    /// The automatic playlist of one of the library's folders.
    Folder(PathBuf),
    Search,
    NowPlaying,
    Settings,
    /// The start page: Spotify's shelves, the playlists, then the computer.
    Home,
    /// Spotify: "Brani che ti piacciono".
    SpLiked,
    /// All the Spotify playlists, by folder.
    SpPlaylists,
    SpPlaylist(String),
    SpAlbums,
    SpAlbum(String),
    SpArtists,
    SpArtist(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    Volume,
    Seek(f32),
}

pub struct LibraryWindow {
    /// The library's folders as a tree, for the sidebar (rebuilt when the library changes).
    folder_tree: spotify_nav::FolderTree,
    /// The Spotify playlist details window, while it is open.
    sp_editor: Option<sp_editor::SpEditor>,
    /// Holds the keyboard for the player keys (space, arrows…) whenever the search field does
    /// not.
    body_focus: FocusHandle,
    playback: Entity<Playback>,
    library: Entity<Library>,
    settings: Entity<SettingsModel>,
    playlists: Entity<Playlists>,
    /// The search section opened with "Mostra tutti".
    search_more: Option<SearchMore>,
    lyrics: Entity<LyricsModel>,
    updates: Entity<Updates>,
    spotify: Entity<crate::spotify::Spotify>,
    /// The library opened on Spotify once it connected (only the first time).
    spotify_home_done: bool,
    page: Page,
    /// Pages to go back to.
    history: Vec<Page>,
    drag: Drag,
    albums_scroll: UniformListScrollHandle,
    artists_scroll: UniformListScrollHandle,
    tracks_scroll: UniformListScrollHandle,
    queue_scroll: UniformListScrollHandle,
    /// A playlist's or folder's tracks.
    list_scroll: UniformListScrollHandle,
    lyrics_scroll: ScrollHandle,
    home_scroll: ScrollHandle,
    last_lyric_line: Option<usize>,
    /// The title last given to the window (the playing track, for the taskbar).
    window_title: String,
    search: Entity<TextInput>,
    settings_page: Entity<SettingsPage>,
    queue_open: bool,
    /// The queue's left edge is being dragged.
    resizing_queue: bool,
    /// The queue's width as last drawn (the setting, kept within what the window allows).
    queue_width_now: f32,
    menu: Option<Menu>,
    /// A playlist being renamed, with its name field.
    renaming: Option<(String, Entity<TextInput>)>,
    /// Tracks picked with Ctrl/⌘+click or Shift+click, in the order they were picked.
    selection: Vec<PathBuf>,
    /// Where a Shift+click range starts, in the list on screen.
    select_anchor: Option<usize>,
    /// The welcome's step, while it shows.
    welcome: Option<usize>,
    /// "Novità" after an update, while they show.
    whats_new: Option<crate::whatsnew::Release>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl LibraryWindow {
    /// The queue's width: the one chosen by dragging, never so wide the library is squeezed.
    pub(super) fn queue_width(&self, cx: &App) -> f32 {
        self.settings.read(cx).value.queue_width.clamp(260.0, 560.0)
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let body_focus = cx.focus_handle();
        window.focus(&body_focus);
        let playback = playback(cx);
        let library = library(cx);
        let settings = settings(cx);
        let playlists = playlists(cx);
        let lyrics = lyrics(cx);
        let updates = updates(cx);
        let spotify = crate::spotify::spotify(cx);
        // Spotify comes first when it is in use.
        let start_page = Page::Home;
        let search = cx.new(|cx| TextInput::new("Cerca brani, album, artisti", cx));
        let settings_page = cx.new(|cx| SettingsPage::new(Section::General, window, cx));
        let welcome = (!settings.read(cx).value.welcome_done).then_some(0);
        // After an update, once: what changed (not on the very first launch).
        let whats_new = {
            let value = &settings.read(cx).value;
            (value.welcome_done && value.seen_version != env!("CARGO_PKG_VERSION"))
                .then(crate::whatsnew::current)
                .flatten()
        };
        if welcome.is_some() {
            settings.update(cx, |s, cx| {
                s.update(cx, |v| {
                    v.seen_version = env!("CARGO_PKG_VERSION").to_owned()
                })
            });
        }
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe_in(&playback, window, |this, _, window, cx| {
                this.update_title(window, cx);
                cx.notify();
            }),
            cx.observe(&library, |_, _, cx| cx.notify()),
            cx.observe(&settings, |_, _, cx| cx.notify()),
            cx.observe(&playlists, |_, _, cx| cx.notify()),
            cx.observe(&lyrics, |this, _, cx| {
                this.last_lyric_line = None;
                cx.notify();
            }),
            cx.observe(&updates, |_, _, cx| cx.notify()),
            cx.observe(&spotify, |this, spotify, cx| {
                // Just signed in: open on Spotify.
                if !this.spotify_home_done
                    && spotify.read(cx).signed_in()
                    && this.page == Page::Albums
                    && this.history.is_empty()
                {
                    this.page = Page::Home;
                }
                if spotify.read(cx).signed_in() {
                    this.spotify_home_done = true;
                }
                cx.notify();
            }),
            cx.subscribe_in(&search, window, Self::on_search_event),
            cx.subscribe(&settings_page, |this, _, _: &BackToLibrary, cx| {
                this.back(cx);
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            folder_tree: spotify_nav::FolderTree::default(),
            sp_editor: None,
            body_focus,
            playback,
            library,
            settings,
            playlists,
            search_more: None,
            lyrics,
            updates,
            spotify,
            spotify_home_done: false,
            page: start_page,
            history: Vec::new(),
            drag: Drag::None,
            home_scroll: ScrollHandle::new(),
            albums_scroll: UniformListScrollHandle::new(),
            artists_scroll: UniformListScrollHandle::new(),
            tracks_scroll: UniformListScrollHandle::new(),
            queue_scroll: UniformListScrollHandle::new(),
            list_scroll: UniformListScrollHandle::new(),
            lyrics_scroll: ScrollHandle::new(),
            last_lyric_line: None,
            window_title: String::new(),
            search,
            settings_page,
            queue_open: false,
            resizing_queue: false,
            queue_width_now: 320.0,
            selection: Vec::new(),
            select_anchor: None,
            menu: None,
            renaming: None,
            welcome,
            whats_new,
            _subscriptions: subscriptions,
        };
        this.update_title(window, cx);
        this
    }

    /// "Title – Artist" while something is loaded, so the taskbar shows the track.
    fn update_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = match self.playback.read(cx).now() {
            Some(now) => match &now.artist {
                Some(artist) => format!("{} – {}", now.title, artist),
                None => now.title.to_string(),
            },
            None => "LumiFi".to_owned(),
        };
        if title != self.window_title {
            window.set_window_title(&title);
            self.window_title = title;
        }
    }

    // Navigation ------------------------------------------------------------------------------

    fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if page != self.page {
            self.clear_selection(cx);
            let previous = std::mem::replace(&mut self.page, page);
            // Each playlist opens at its top.
            self.list_scroll = UniformListScrollHandle::new();
            if previous != Page::Search {
                self.history.push(previous);
            }
            cx.notify();
        }
    }

    // Selection ------------------------------------------------------------------------------

    /// Ctrl/⌘+click picks or drops one track, Shift+click picks a run of them. Returns true
    /// when the click was about selecting (and must not play anything).
    fn select_click(
        &mut self,
        list: &[PathBuf],
        index: usize,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        if index >= list.len() {
            return false;
        }
        if modifiers.shift {
            let anchor = self
                .select_anchor
                .filter(|&a| a < list.len())
                .unwrap_or(index);
            let (low, high) = (anchor.min(index), anchor.max(index));
            if !modifiers.secondary() {
                self.selection.clear();
            }
            for path in &list[low..=high] {
                if !self.selection.contains(path) {
                    self.selection.push(path.clone());
                }
            }
            cx.notify();
            return true;
        }
        if modifiers.secondary() {
            let path = &list[index];
            match self.selection.iter().position(|p| p == path) {
                Some(at) => {
                    self.selection.remove(at);
                }
                None => self.selection.push(path.clone()),
            }
            self.select_anchor = Some(index);
            cx.notify();
            return true;
        }
        self.select_anchor = Some(index);
        if !self.selection.is_empty() {
            self.selection.clear();
            cx.notify();
        }
        false
    }

    /// The tracks a menu opened on `path` acts on: the whole selection when `path` is in it.
    fn menu_paths(&self, path: &Path) -> Vec<PathBuf> {
        if self.selection.len() > 1 && self.selection.iter().any(|p| p == path) {
            self.selection.clone()
        } else {
            vec![path.to_path_buf()]
        }
    }

    fn is_selected(&self, path: &Path) -> bool {
        self.selection.iter().any(|p| p == path)
    }

    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            self.selection.clear();
            cx.notify();
        }
        self.select_anchor = None;
    }

    /// The tracks listed on the page in view, for Ctrl+A.
    fn page_tracks(&self, cx: &App) -> Vec<PathBuf> {
        let data = self.library.read(cx).data();
        match &self.page {
            Page::Tracks => data.tracks.iter().map(|t| t.path.clone()).collect(),
            Page::Album(index) => data.album_paths(*index),
            Page::Playlist(name) => self
                .playlists
                .read(cx)
                .get(name)
                .map(|p| p.tracks.clone())
                .unwrap_or_default(),
            Page::Folder(folder) => self.folder_list(folder, cx).tracks,
            Page::SpLiked => crate::spotify::liked_paths(),
            Page::SpPlaylist(id) => crate::spotify::catalog()
                .read()
                .ok()
                .and_then(|c| c.playlist(id).map(|p| p.tracks.clone()))
                .unwrap_or_default()
                .iter()
                .map(|t| crate::spotify::track_path(t))
                .collect(),
            Page::SpAlbum(id) => crate::spotify::catalog()
                .read()
                .ok()
                .and_then(|c| c.album(id).map(|a| a.tracks.clone()))
                .unwrap_or_default()
                .iter()
                .map(|t| crate::spotify::track_path(t))
                .collect(),
            Page::Search => {
                let query = self.search.read(cx).text().to_owned();
                data.search(&query)
                    .tracks
                    .iter()
                    .map(|&i| data.tracks[i].path.clone())
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// A top-level page from the sidebar: no way back from there.
    fn go_root(&mut self, page: Page, cx: &mut Context<Self>) {
        self.history.clear();
        self.page = page;
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Search && self.search_more.take().is_some() {
            cx.notify();
            return;
        }
        self.page = self.history.pop().unwrap_or(Page::Albums);
        cx.notify();
    }

    pub fn show_settings(&mut self, section: Option<Section>, cx: &mut Context<Self>) {
        if let Some(section) = section {
            self.settings_page.update(cx, |p, cx| p.show(section, cx));
        }
        self.go(Page::Settings, cx);
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.search.read(cx).focus_handle_ref().clone();
        window.focus(&focus);
        self.search.update(cx, |s, cx| s.select_all_text(cx));
    }

    fn on_search_event(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed => {
                self.search_more = None;
                let query = input.read(cx).text().to_owned();
                self.spotify.update(cx, |s, cx| s.search(&query, cx));
                let empty = query.trim().is_empty();
                if empty {
                    if self.page == Page::Search {
                        self.back(cx);
                    }
                } else if self.page != Page::Search {
                    self.go(Page::Search, cx);
                }
                cx.notify();
            }
            InputEvent::Submit => {
                // Enter plays the first track found: on Spotify, or else on the computer.
                let query = input.read(cx).text().to_owned();
                let spotify_tracks: Vec<PathBuf> = self
                    .spotify
                    .read(cx)
                    .found
                    .as_ref()
                    .filter(|f| f.query == query.trim())
                    .map(|f| {
                        f.tracks
                            .iter()
                            .map(|t| crate::spotify::track_path(t))
                            .collect()
                    })
                    .unwrap_or_default();
                if !spotify_tracks.is_empty() {
                    self.playback
                        .update(cx, |p, cx| p.play_list(spotify_tracks, 0, cx));
                    return;
                }
                let data = self.library.read(cx).data();
                let found = data.search(&query);
                if !found.tracks.is_empty() {
                    let paths = found
                        .tracks
                        .iter()
                        .map(|&i| data.tracks[i].path.clone())
                        .collect();
                    self.playback.update(cx, |p, cx| p.play_list(paths, 0, cx));
                }
            }
            InputEvent::Cancel => {
                input.update(cx, |i, cx| i.set_text("", cx));
                window.focus(&self.body_focus);
            }
        }
    }

    // Playing ---------------------------------------------------------------------------------

    fn play_album(&mut self, album: usize, start: usize, shuffle: bool, cx: &mut Context<Self>) {
        let paths = self.library.read(cx).data().album_paths(album);
        self.play_paths(paths, start, shuffle, cx);
    }

    fn play_paths(
        &mut self,
        paths: Vec<PathBuf>,
        start: usize,
        shuffle: bool,
        cx: &mut Context<Self>,
    ) {
        self.playback.update(cx, |p, cx| {
            if p.is_shuffled() != shuffle {
                p.toggle_shuffle(cx);
            }
            p.play_list(paths, start, cx);
        });
    }

    /// "Riproduci" on a list: from the first track, or from a random one when shuffle is on (as
    /// in Spotify, the shuffle button decides).
    pub(super) fn play_list_as_set(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let shuffle = self.playback.read(cx).is_shuffled();
        let start = if shuffle {
            pages::random_start(paths.len())
        } else {
            0
        };
        self.play_paths(paths, start, shuffle, cx);
    }

    /// "Casuale" on a list: when the list is the one playing it turns shuffle on or off;
    /// otherwise it plays the list shuffled.
    pub(super) fn shuffle_list(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let playing_this = self
            .playback
            .read(cx)
            .current_path()
            .is_some_and(|p| paths.iter().any(|x| x == p));
        if playing_this {
            self.playback.update(cx, |p, cx| p.toggle_shuffle(cx));
        } else {
            let start = pages::random_start(paths.len());
            self.play_paths(paths, start, true, cx);
        }
    }

    /// A click on a track: the one already loaded pauses or resumes, any other starts.
    fn click_track(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
        start: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        if self.playback.read(cx).current_path() == Some(path) {
            self.playback.update(cx, |p, cx| p.toggle_play(cx));
        } else {
            start(self, cx);
        }
    }

    fn row_state(&self, path: &Path, cx: &App) -> (bool, bool) {
        let playback = self.playback.read(cx);
        let current = playback.current_path() == Some(path);
        (current, current && !playback.is_paused())
    }

    fn slide_volume(&mut self, event: SlideEvent, cx: &mut Context<Self>) {
        let (SlideEvent::Move(at) | SlideEvent::End(at)) = event;
        self.drag = match event {
            SlideEvent::Move(_) => Drag::Volume,
            SlideEvent::End(_) => Drag::None,
        };
        self.playback.update(cx, |p, cx| p.set_volume(at, cx));
        if matches!(event, SlideEvent::End(_)) {
            save_volume(cx);
        }
        cx.notify();
    }

    fn slide_seek(&mut self, event: SlideEvent, cx: &mut Context<Self>) {
        if self
            .playback
            .read(cx)
            .now()
            .and_then(|n| n.duration)
            .is_none()
        {
            return;
        }
        match event {
            SlideEvent::Move(at) => self.drag = Drag::Seek(at),
            SlideEvent::End(at) => {
                self.drag = Drag::None;
                self.playback.update(cx, |p, cx| p.seek_fraction(at, cx));
            }
        }
        cx.notify();
    }

    /// The album the playing track belongs to.
    fn playing_album(&self, cx: &App) -> Option<usize> {
        let path = self.playback.read(cx).current_path()?.to_path_buf();
        let data = self.library.read(cx).data();
        data.by_path.get(&path).map(|&i| data.tracks[i].album_index)
    }

    // Menus -----------------------------------------------------------------------------------

    fn open_menu(&mut self, position: Point<Pixels>, items: Vec<MenuItem>, cx: &mut Context<Self>) {
        self.menu = Some(Menu { position, items });
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// Right-click on one or more tracks. `in_playlist`: the playlist page they are shown on.
    fn track_menu(
        &mut self,
        paths: Vec<PathBuf>,
        position: Point<Pixels>,
        in_playlist: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let mut items = Vec::new();
        let p = paths.clone();
        let first_label: SharedString = if paths.len() > 1 {
            format!("Riproduci dopo · {} brani", paths.len()).into()
        } else {
            "Riproduci dopo".into()
        };
        items.push(MenuItem::new(
            first_label,
            Some("play-next"),
            move |this, _, cx| {
                let p = p.clone();
                this.playback.update(cx, |pb, cx| pb.play_next(p, cx));
            },
        ));
        let p = paths.clone();
        items.push(MenuItem::new(
            "Aggiungi alla coda",
            Some("queue"),
            move |this, _, cx| {
                let p = p.clone();
                this.playback.update(cx, |pb, cx| pb.add_to_queue(p, cx));
            },
        ));
        let lists = self.playlists.read(cx);
        let single = (paths.len() == 1).then(|| paths[0].clone());
        let favorite = single.as_ref().is_some_and(|p| lists.is_favorite(p));
        let p = paths.clone();
        let all_spotify = paths.iter().all(|p| crate::spotify::is_spotify(p));
        items.push(
            MenuItem::new(
                match (all_spotify, favorite) {
                    (true, true) => "Togli da Brani che ti piacciono",
                    (true, false) => "Aggiungi a Brani che ti piacciono",
                    (false, true) => "Togli dai Preferiti",
                    (false, false) => "Aggiungi ai Preferiti",
                },
                Some("heart"),
                move |this, _, cx| {
                    let p = p.clone();
                    this.playlists.update(cx, |l, cx| {
                        if all_spotify {
                            for path in &p {
                                if l.is_favorite(path) == favorite {
                                    l.toggle_favorite(path, cx);
                                }
                            }
                        } else if favorite {
                            for path in &p {
                                l.remove_track(FAVORITES, path, cx);
                            }
                        } else {
                            l.add(FAVORITES, p, cx);
                        }
                    });
                },
            )
            .separated(),
        );
        for list in lists.all().iter().filter(|l| !l.is_favorites()) {
            let name = list.name.clone();
            let p = paths.clone();
            items.push(MenuItem::new(
                format!("Aggiungi a «{}»", list.name),
                Some("playlist"),
                move |this, _, cx| {
                    let p = p.clone();
                    this.playlists.update(cx, |l, cx| l.add(&name, p, cx));
                },
            ));
        }
        let p = paths.clone();
        items.push(MenuItem::new(
            "Nuova playlist con questi brani",
            Some("plus"),
            move |this, window, cx| {
                let p = p.clone();
                let name = this.playlists.update(cx, |l, cx| {
                    let name = l.create(cx);
                    l.add(&name, p, cx);
                    name
                });
                this.go(Page::Playlist(name.clone()), cx);
                this.start_rename(name, window, cx);
            },
        ));
        // Spotify playlists the account can change: the pinned ones first.
        if all_spotify {
            let pins = self.settings.read(cx).value.spotify_pins.clone();
            let mut own: Vec<(String, String)> = crate::spotify::catalog()
                .read()
                .map(|c| {
                    c.playlists
                        .iter()
                        .filter(|p| p.editable)
                        .map(|p| (p.id.clone(), p.name.clone()))
                        .collect()
                })
                .unwrap_or_default();
            own.sort_by_key(|(id, _)| pins.iter().position(|p| p == id).unwrap_or(usize::MAX));
            let current = in_playlist
                .as_deref()
                .and_then(|l| l.strip_prefix("spotify:playlist:"))
                .map(str::to_owned);
            let mut first = true;
            for (id, name) in own
                .into_iter()
                .filter(|(id, _)| Some(id) != current.as_ref())
                .take(12)
            {
                let p = paths.clone();
                let mut item = MenuItem::new(
                    format!("Aggiungi a «{name}» su Spotify"),
                    Some("playlist"),
                    move |this, _, cx| this.add_to_spotify_playlist(&id, p.clone(), cx),
                );
                if first {
                    item = item.separated();
                    first = false;
                }
                items.push(item);
            }
            let tracks: Vec<String> = paths
                .iter()
                .filter_map(|p| crate::spotify::track_id(p).map(str::to_owned))
                .collect();
            let mut item = MenuItem::new(
                "Nuova playlist Spotify con questi brani",
                Some("plus"),
                move |this, window, cx| this.open_sp_editor_with(None, tracks.clone(), window, cx),
            );
            if first {
                item = item.separated();
            }
            items.push(item);
        }
        if let Some(list) = in_playlist {
            let p = paths.clone();
            items.push(
                MenuItem::new(
                    "Togli da questa playlist",
                    Some("trash"),
                    move |this, _, cx| {
                        let p = p.clone();
                        if let Some(id) = list.strip_prefix("spotify:playlist:") {
                            this.remove_from_spotify_playlist(id, p, cx);
                            return;
                        }
                        let list = list.clone();
                        this.playlists.update(cx, |l, cx| {
                            for path in &p {
                                l.remove_track(&list, path, cx);
                            }
                        });
                    },
                )
                .separated()
                .danger(),
            );
        }
        if let Some(id) = single.as_deref().and_then(crate::spotify::track_id) {
            let track = crate::spotify::catalog()
                .read()
                .ok()
                .and_then(|c| c.tracks.get(id).cloned());
            if let Some(track) = track {
                let mut first = true;
                if !track.album_id.is_empty() {
                    let album = track.album_id.clone();
                    items.push(
                        MenuItem::new("Vai all'album", Some("album"), move |this, _, cx| {
                            this.go(Page::SpAlbum(album.clone()), cx)
                        })
                        .separated(),
                    );
                    first = false;
                }
                if let Some(artist) = track.artist_ids.first().filter(|a| !a.is_empty()) {
                    let artist = artist.clone();
                    let item =
                        MenuItem::new("Vai all'artista", Some("artist"), move |this, _, cx| {
                            this.go(Page::SpArtist(artist.clone()), cx)
                        });
                    items.push(if first { item.separated() } else { item });
                }
            }
        } else if let Some(path) = single {
            let data = self.library.read(cx).data();
            if let Some(&i) = data.by_path.get(&path) {
                let album = data.tracks[i].album_index;
                items.push(
                    MenuItem::new("Vai all'album", Some("album"), move |this, _, cx| {
                        this.go(Page::Album(album), cx)
                    })
                    .separated(),
                );
            }
        }
        self.open_menu(position, items, cx);
    }

    fn playlist_menu(&mut self, name: String, position: Point<Pixels>, cx: &mut Context<Self>) {
        let mut items = Vec::new();
        let n = name.clone();
        items.push(MenuItem::new(
            "Riproduci",
            Some("play"),
            move |this, _, cx| {
                let tracks = this
                    .playlists
                    .read(cx)
                    .get(&n)
                    .map(|p| p.tracks.clone())
                    .unwrap_or_default();
                this.play_paths(tracks, 0, false, cx);
            },
        ));
        if name != FAVORITES {
            let n = name.clone();
            items.push(
                MenuItem::new("Rinomina", Some("edit"), move |this, window, cx| {
                    this.start_rename(n.clone(), window, cx)
                })
                .separated(),
            );
            let n = name.clone();
            items.push(
                MenuItem::new("Elimina playlist", Some("trash"), move |this, _, cx| {
                    let n = n.clone();
                    this.playlists.update(cx, |l, cx| l.delete(&n, cx));
                    if this.page == Page::Playlist(n) {
                        this.go_root(Page::Albums, cx);
                    }
                })
                .danger(),
            );
        }
        self.open_menu(position, items, cx);
    }

    fn start_rename(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new("Nome della playlist", cx);
            input.set_text(name.clone(), cx);
            input.select_all_text(cx);
            input
        });
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                |this, input, event, window, cx| match event {
                    InputEvent::Submit => {
                        if let Some((old, _)) = this.renaming.take() {
                            let new_name = input.read(cx).text().to_owned();
                            let name = this
                                .playlists
                                .update(cx, |l, cx| l.rename(&old, &new_name, cx));
                            if this.page == Page::Playlist(old) {
                                this.page = Page::Playlist(name);
                            }
                        }
                        window.focus(&this.body_focus);
                        cx.notify();
                    }
                    InputEvent::Cancel => {
                        this.renaming = None;
                        window.focus(&this.body_focus);
                        cx.notify();
                    }
                    InputEvent::Changed => {}
                },
            );
        self._subscriptions.push(subscription);
        let focus = input.read(cx).focus_handle_ref().clone();
        window.focus(&focus);
        self.renaming = Some((name, input));
        cx.notify();
    }

    fn new_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.playlists.update(cx, |l, cx| l.create(cx));
        self.go(Page::Playlist(name.clone()), cx);
        self.start_rename(name, window, cx);
    }
}

impl Render for LibraryWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.queue_width_now = self.queue_width(cx);
        // Synced lyrics move with the music: the clock ticks faster while they show.
        self.playback
            .read(cx)
            .set_fine_clock(self.page == Page::NowPlaying);
        let theme = Theme::current(window, cx);
        let compact = f32::from(window.viewport_size().width) < COMPACT_WIDTH;
        // The search field follows the theme.
        self.search.update(cx, |input, _| {
            input.placeholder_color = theme.faint.into();
            input.cursor_color = theme.accent.into();
            input.selection_color = theme.accent_soft.into();
        });
        let body = if self.page == Page::Settings {
            let page = self
                .settings_page
                .update(cx, |page, cx| page.render_page(window, cx));
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(page)
                .into_any_element()
        } else {
            let folder_rows = self.folder_rows(cx);
            let content = match self.page.clone() {
                Page::Albums => self.render_albums(&theme, compact, window, cx),
                Page::Album(index) => self.render_album(index, &theme, compact, cx),
                Page::Artists => self.render_artists(&theme, cx),
                Page::Artist(index) => self.render_artist(index, &theme, compact, window, cx),
                Page::Tracks => self.render_tracks(&theme, compact, cx),
                Page::Playlist(name) => self.render_playlist(&name, &theme, compact, cx),
                Page::Folder(folder) => self.render_folder(&folder, &theme, compact, cx),
                Page::Search => self.render_search(&theme, compact, window, cx),
                Page::NowPlaying => self.render_now_playing(&theme, cx),
                Page::Settings => div().into_any_element(),
                Page::Home => self.render_home(&theme, compact, window, cx),
                Page::SpPlaylists => self.render_sp_playlists(&theme, compact, window, cx),
                Page::SpLiked => self.render_sp_liked(&theme, compact, cx),
                Page::SpPlaylist(id) => self.render_sp_playlist(&id, &theme, compact, cx),
                Page::SpAlbums => self.render_sp_albums(&theme, compact, window, cx),
                Page::SpAlbum(id) => self.render_sp_album(&id, &theme, compact, cx),
                Page::SpArtists => self.render_sp_artists(&theme, compact, window, cx),
                Page::SpArtist(id) => self.render_sp_artist(&id, &theme, compact, cx),
            };
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.render_sidebar(&theme, compact, folder_rows, window, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(content),
                )
                .when(self.queue_open, |d| d.child(self.render_queue(&theme, cx)))
                .into_any_element()
        };
        div()
            .id("library-window")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.ground)
            .text_color(theme.text)
            .font_family(crate::theme::ui_font(cx))
            .text_size(px(13.))
            .on_action(
                cx.listener(|this, _: &crate::whatsnew::ShowWhatsNew, _, cx| {
                    this.whats_new = crate::whatsnew::current();
                    cx.notify();
                }),
            )
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                // A .lumitheme dropped here is installed and used.
                if let Some(file) = paths.iter().find(|p| {
                    p.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("lumitheme"))
                }) {
                    match crate::themes::install(file) {
                        Ok(id) => this.settings.update(cx, |s, cx| {
                            s.update(cx, |v| v.library_theme = format!("file:{id}"))
                        }),
                        Err(error) => this.spotify.update(cx, |s, cx| {
                            s.notify_user(format!("Tema non installato: {error:#}"), cx)
                        }),
                    }
                    return;
                }
                // A .lumiskin dropped here is installed and put on the mini player.
                if !crate::skin::take_dropped(&paths, cx) {
                    this.playback.update(cx, |p, cx| p.open_paths(paths, cx));
                }
            }))
            .when(self.resizing_queue, |d| {
                d.cursor_col_resize()
                    .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, window, cx| {
                        let width = (f32::from(window.viewport_size().width)
                            - f32::from(e.position.x))
                        .clamp(260.0, 560.0)
                        .round();
                        this.settings
                            .update(cx, |s, cx| s.update_quietly(cx, |v| v.queue_width = width));
                        cx.notify();
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| {
                            this.resizing_queue = false;
                            this.settings.update(cx, |s, cx| s.update(cx, |_| {}));
                            cx.notify();
                        }),
                    )
            })
            .child(self.render_header(&theme, window, cx))
            .child(
                div()
                    .id("library-body")
                    .key_context(PLAYER_CONTEXT)
                    .track_focus(&self.body_focus)
                    .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                        this.selection = this.page_tracks(cx);
                        cx.notify();
                    }))
                    .on_action(
                        cx.listener(|this, _: &ClearSelection, _, cx| this.clear_selection(cx)),
                    )
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(body),
            )
            .child(self.render_player_bar(&theme, compact, cx))
            .children(self.render_overlays(&theme, cx))
    }
}

// Header (the window's title bar) -------------------------------------------------------------

impl LibraryWindow {
    fn render_header(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let update = self.updates.read(cx).available().map(|r| r.version.clone());
        let maximized = window.is_maximized();
        // Centred on the window: both sides take the same room, so the field sits in the middle
        // whatever is on the right.
        let right_side = if cfg!(target_os = "macos") {
            200.
        } else {
            340.
        } + if update.is_some() { 112. } else { 0. };
        let search_width =
            (f32::from(window.viewport_size().width) - 2.0 * right_side).clamp(180., 420.);
        let stop = |_: &MouseDownEvent, _: &mut Window, cx: &mut App| cx.stop_propagation();
        let window_button = |id: &'static str, icon_name: &'static str, close: bool| {
            let group = SharedString::from(format!("{id}-group"));
            div()
                .id(id)
                .group(group.clone())
                .w(px(46.))
                .h(px(HEADER_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .when(close, |d| d.hover(|d| d.bg(gpui::rgb(0xe81123))))
                .when(!close, |d| d.hover(|d| d.bg(theme.hover)))
                .child(
                    gpui::svg()
                        .path(SharedString::from(format!("icons/{icon_name}.svg")))
                        .size(px(14.))
                        .text_color(theme.muted)
                        .when(close, |s| {
                            s.group_hover(group, |s| s.text_color(gpui::rgb(0xffffff)))
                        }),
                )
                .on_mouse_down(MouseButton::Left, stop)
        };
        // In the settings, as in LumiPDF: "← Libreria" on the left and the title in the middle.
        let in_settings = self.page == Page::Settings;
        let left_item: gpui::AnyElement = if in_settings {
            div()
                .id("settings-back")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .h(px(30.))
                .px(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.))
                .hover(|d| d.bg(theme.hover))
                .child(icon("back", 15., theme.text))
                .child("Libreria")
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.back(cx)))
                .into_any_element()
        } else {
            div()
                .id("logo")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .px(px(6.))
                .py(px(4.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(theme.hover))
                .child(logo(22., theme))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::BOLD)
                        .child("LumiFi"),
                )
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_settings(None, cx)))
                .into_any_element()
        };
        div()
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .bg(theme.bar)
            .border_b_1()
            .border_color(theme.hairline)
            // Behind everything: drag to move the window, double-click to maximize it.
            .child(div().id("title-drag").absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                |event: &MouseDownEvent, window, _| {
                    if event.click_count >= 2 {
                        platform::toggle_maximize(window);
                    } else {
                        platform::start_drag(window);
                    }
                },
            ))
            .child(
                div()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .flex()
                    // A spacer rather than padding: with padding the flex sides would not
                    // share the room equally and the search field would sit off centre.
                    .child(div().flex_none().w(px(if cfg!(target_os = "macos") {
                        86.
                    } else {
                        16.
                    })))
                    .child(left_item),
            )
            .child(
                div()
                    .flex_none()
                    .mx(px(12.))
                    .w(px(search_width))
                    .when(in_settings, |d| {
                        d.h(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child("Impostazioni")
                    })
                    .when(!in_settings, |d| {
                        d.child(
                            div()
                                .id("search-box")
                                .w_full()
                                .h(px(32.))
                                .px(px(12.))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .rounded(px(8.))
                                .bg(theme.field)
                                .text_size(px(13.))
                                .child(icon("search", 14., theme.muted))
                                .child(div().flex_1().min_w_0().child(self.search.clone()))
                                .on_mouse_down(MouseButton::Left, stop)
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.focus_search(window, cx)
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(12.))
                    .when_some(update, |d, _version| {
                        d.child(
                            div()
                                .id("update-pill")
                                .relative()
                                .h(px(30.))
                                .px(px(12.))
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(6.))
                                .rounded_full()
                                .bg(theme.accent)
                                .text_color(theme.on_accent)
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .cursor_pointer()
                                .child(icon("download", 13., theme.on_accent))
                                .child("Aggiorna")
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(-3.))
                                        .right(px(-3.))
                                        .size(px(10.))
                                        .rounded_full()
                                        .bg(gpui::rgb(0xffffff))
                                        .border_2()
                                        .border_color(theme.bar),
                                )
                                .on_mouse_down(MouseButton::Left, stop)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.updates.update(cx, |u, cx| u.set_dialog(true, cx))
                                })),
                        )
                    })
                    .child(
                        div()
                            .id("settings-button")
                            .size(px(36.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .when(self.page == Page::Settings, |d| d.bg(theme.accent_soft))
                            .hover(|d| d.bg(theme.hover))
                            .child(icon(
                                "settings",
                                17.,
                                if self.page == Page::Settings {
                                    theme.accent_text
                                } else {
                                    theme.muted
                                },
                            ))
                            .on_mouse_down(MouseButton::Left, stop)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if this.page == Page::Settings {
                                    this.back(cx)
                                } else {
                                    this.show_settings(None, cx)
                                }
                            })),
                    )
                    // Windows and Linux: our own window buttons (macOS keeps its three dots at left).
                    .when(!cfg!(target_os = "macos"), |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_none()
                                .ml(px(4.))
                                .child(
                                    window_button("win-min", "win-min", false)
                                        .on_click(|_, window, _| window.minimize_window()),
                                )
                                .child(
                                    window_button(
                                        "win-max",
                                        if maximized { "win-restore" } else { "win-max" },
                                        false,
                                    )
                                    .on_click(|_, window, _| platform::toggle_maximize(window)),
                                )
                                .child(window_button("win-close", "win-close", true).on_click(
                                    |_, window, cx| {
                                        if !crate::windows::close_library(window, cx) {
                                            window.remove_window()
                                        }
                                    },
                                )),
                        )
                    })
                    .when(cfg!(target_os = "macos"), |d| {
                        d.child(div().flex_none().w(px(16.)))
                    }),
            )
    }

    fn render_sidebar(
        &self,
        theme: &Theme,
        compact: bool,
        folder_rows: Vec<(PathBuf, usize, bool, bool)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let _ = window;
        let section = |label: &'static str| {
            div()
                .px(px(10.))
                .pb(px(6.))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.faint)
                .child(label)
        };
        let current = match &self.page {
            Page::Album(_) => Page::Albums,
            Page::Artist(_) => Page::Artists,
            Page::SpAlbum(_) | Page::SpAlbums | Page::SpArtist(_) | Page::SpArtists => Page::Home,
            Page::SpPlaylist(id) if !self.settings.read(cx).value.spotify_pins.contains(id) => {
                Page::SpPlaylists
            }
            page => page.clone(),
        };
        let item = |id: SharedString, icon_name: &'static str, label: SharedString, page: Page| {
            let active = current == page;
            div()
                .id(gpui::ElementId::Name(id))
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .when(compact, |d| d.justify_center())
                .gap(px(10.))
                .rounded(px(7.))
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(theme.accent_soft)
                        .text_color(theme.accent_text)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |d| d.hover(|d| d.bg(theme.hover)))
                .child(icon(
                    icon_name,
                    15.,
                    if active {
                        theme.accent_text
                    } else {
                        theme.text
                    },
                ))
                .when(!compact, |d| {
                    d.child(div().min_w_0().truncate().child(label))
                })
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.go_root(page.clone(), cx)),
                )
        };
        let library = self.library.read(cx);
        let data = library.data();
        let scan = library.scan_progress();
        let lists: Vec<(String, bool)> = self
            .playlists
            .read(cx)
            .all()
            .iter()
            .map(|p| (p.name.clone(), p.is_favorites()))
            .collect();
        let renaming = self.renaming.clone();
        // Spotify, first: liked songs, albums, artists and the playlists with their covers.
        let sp_status = self.spotify.read(cx).status.clone();
        let sp_lists: Vec<(String, String, Option<PathBuf>)> = crate::spotify::catalog()
            .read()
            .map(|c| {
                c.playlists
                    .iter()
                    .map(|p| {
                        (
                            p.id.clone(),
                            p.name.clone(),
                            p.image
                                .as_deref()
                                .and_then(crate::spotify::covers::cover_path),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let sp_known = sp_status == crate::spotify::Status::SignedIn
            || sp_status == crate::spotify::Status::Connecting
            || !sp_lists.is_empty();
        let sp_playlist_item = |id: String, name: String, picture: Option<PathBuf>| {
            let page = Page::SpPlaylist(id.clone());
            let active = current == page;
            div()
                .id(gpui::ElementId::Name(format!("nav-sp-{id}").into()))
                .h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .when(compact, |d| d.justify_center())
                .gap(px(10.))
                .rounded(px(7.))
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(theme.accent_soft)
                        .text_color(theme.accent_text)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!active, |d| d.hover(|d| d.bg(theme.hover)))
                .child(parts::cover(picture.as_deref(), Some(16.), 3., theme))
                .when(!compact, |d| {
                    d.child(div().min_w_0().truncate().child(name))
                })
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.go_root(page.clone(), cx)),
                )
        };
        // Pinned Spotify playlists, in the order chosen; dragged to reorder.
        let pins: Vec<(String, String, Option<PathBuf>)> = {
            let order = self.settings.read(cx).value.spotify_pins.clone();
            crate::spotify::catalog()
                .read()
                .map(|c| {
                    order
                        .iter()
                        .filter_map(|id| c.playlist(id))
                        .map(|p| {
                            (
                                p.id.clone(),
                                p.name.clone(),
                                p.image
                                    .as_deref()
                                    .and_then(crate::spotify::covers::cover_path),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let accent = theme.accent;
        let accent_soft = theme.accent_soft;
        let this_weak = cx.entity().downgrade();
        let top = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(item("nav-home".into(), "home", "Home".into(), Page::Home))
            .when(sp_known, |d| {
                d.child(item(
                    "nav-sp-liked".into(),
                    "heart",
                    "Brani che ti piacciono".into(),
                    Page::SpLiked,
                ))
            })
            .child(item(
                "nav-search".into(),
                "search",
                "Cerca".into(),
                Page::Search,
            ))
            .when(!sp_known && !compact, |d| {
                d.child(
                    div()
                        .id("sp-connect")
                        .mt(px(8.))
                        .mx(px(4.))
                        .p(px(10.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(theme.hairline_strong)
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(theme.muted)
                        .cursor_pointer()
                        .hover(|d| d.bg(theme.hover))
                        .child(match &sp_status {
                            crate::spotify::Status::SigningIn => crate::spotify::core::phase(),
                            crate::spotify::Status::Failed(error) => {
                                format!("Spotify non è collegato: {error}")
                            }
                            _ => "Accedi con Spotify Premium: le tue playlist compaiono qui."
                                .to_owned(),
                        })
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.go_root(Page::SpLiked, cx)
                        })),
                )
            });
        let sp_section = div().flex().flex_col().gap(px(2.)).when(sp_known, |d| {
            d.when(!compact, |d| d.child(section("SPOTIFY")))
                .child(item(
                    "nav-sp-playlists".into(),
                    "folder",
                    "Playlist Spotify".into(),
                    Page::SpPlaylists,
                ))
                .children(pins.into_iter().map(|(id, name, picture)| {
                    let menu_id = id.clone();
                    let drop_id = id.clone();
                    let this = this_weak.clone();
                    let drop_tracks = this_weak.clone();
                    let tracks_target = id.clone();
                    sp_playlist_item(id.clone(), name.clone(), picture)
                        .on_drag(
                            PinDrag {
                                id: id.clone(),
                                title: name.clone().into(),
                            },
                            |drag, _, _, cx| cx.new(|_| drag.clone()),
                        )
                        .drag_over::<PinDrag>(move |style, _, _, _| {
                            style.border_t_2().border_color(accent)
                        })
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
                }))
        });
        div()
            .id("sidebar")
            .w(px(if compact {
                SIDEBAR_COMPACT
            } else {
                SIDEBAR_WIDTH
            }))
            .h_full()
            .flex_none()
            .px(px(10.))
            .py(px(16.))
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.hairline)
            .flex()
            .flex_col()
            .gap(px(18.))
            .overflow_y_scroll()
            .child(top)
            .child(sp_section)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .when(!compact, |d| d.child(section("SUL COMPUTER")))
                    .child(item(
                        "nav-albums".into(),
                        "grid",
                        "Album".into(),
                        Page::Albums,
                    ))
                    .child(item(
                        "nav-artists".into(),
                        "artist",
                        "Artisti".into(),
                        Page::Artists,
                    ))
                    .child(item(
                        "nav-tracks".into(),
                        "note",
                        "Brani".into(),
                        Page::Tracks,
                    ))
                    // One automatic playlist per library folder, and per subfolder.
                    .children(folder_rows.into_iter().map(
                        |(folder, depth, has_children, open)| {
                            let name = pages::folder_name(&folder);
                            let toggle = folder.clone();
                            let page = Page::Folder(folder.clone());
                            let active = current == page;
                            div()
                                .id(gpui::ElementId::Name(
                                    format!("nav-folder-{}", folder.display()).into(),
                                ))
                                .h(px(30.))
                                .pl(px(if compact {
                                    10.
                                } else {
                                    4. + 14. * depth as f32
                                }))
                                .pr(px(10.))
                                .flex()
                                .items_center()
                                .when(compact, |d| d.justify_center())
                                .gap(px(6.))
                                .rounded(px(7.))
                                .cursor_pointer()
                                .when(active, |d| {
                                    d.bg(theme.accent_soft)
                                        .text_color(theme.accent_text)
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .when(!active, |d| d.hover(|d| d.bg(theme.hover)))
                                .when(!compact, |d| {
                                    d.child(
                                        div()
                                            .id(gpui::ElementId::Name(
                                                format!("fold-{}", folder.display()).into(),
                                            ))
                                            .size(px(16.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(4.))
                                            .when(has_children, |d| {
                                                d.hover(|d| d.bg(theme.hover))
                                                    .child(icon(
                                                        if open {
                                                            "chevron-down"
                                                        } else {
                                                            "chevron-right"
                                                        },
                                                        12.,
                                                        theme.muted,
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
                                .child(icon(
                                    "folder",
                                    15.,
                                    if active {
                                        theme.accent_text
                                    } else {
                                        theme.text
                                    },
                                ))
                                .when(!compact, |d| {
                                    d.child(div().min_w_0().truncate().child(name))
                                })
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.go_root(page.clone(), cx)
                                }))
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .when(!compact, |d| d.child(section("PLAYLIST LUMIFI")))
                    .children(lists.into_iter().map(|(name, favorites)| {
                        let editing = renaming
                            .as_ref()
                            .filter(|(n, _)| *n == name)
                            .map(|(_, input)| input.clone());
                        match editing {
                            Some(input) if !compact => div()
                                .h(px(32.))
                                .px(px(10.))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .rounded(px(7.))
                                .bg(theme.field)
                                .border_1()
                                .border_color(theme.accent)
                                .child(icon("playlist", 15., theme.text))
                                .child(input)
                                .into_any_element(),
                            _ => {
                                let menu_name = name.clone();
                                item(
                                    format!("nav-playlist-{name}").into(),
                                    if favorites { "heart" } else { "playlist" },
                                    name.clone().into(),
                                    Page::Playlist(name.clone()),
                                )
                                .on_mouse_up(
                                    MouseButton::Right,
                                    cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                                        this.playlist_menu(menu_name.clone(), event.position, cx)
                                    }),
                                )
                                .into_any_element()
                            }
                        }
                    }))
                    .child(
                        div()
                            .id("new-playlist")
                            .h(px(32.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .when(compact, |d| d.justify_center())
                            .gap(px(10.))
                            .rounded(px(7.))
                            .text_color(theme.muted)
                            .cursor_pointer()
                            .hover(|d| d.bg(theme.hover))
                            .child(icon("plus", 15., theme.muted))
                            .when(!compact, |d| d.child("Nuova playlist"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.new_playlist(window, cx)
                            })),
                    ),
            )
            .child(div().flex_1())
            .when(!compact, |d| {
                d.child(
                    div()
                        .px(px(10.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .text_size(px(11.5))
                        .text_color(theme.muted)
                        .child(format!(
                            "{} brani · {} album",
                            thousands(data.tracks.len()),
                            thousands(data.albums.len())
                        ))
                        .when_some(scan, |d, (read, found)| {
                            d.child(if found == 0 {
                                "Cerco la musica…".to_string()
                            } else {
                                format!("Leggo la libreria: {read} di {found}")
                            })
                            .child(plain_bar(
                                if found == 0 {
                                    0.0
                                } else {
                                    read as f32 / found as f32
                                },
                                3.,
                                theme,
                            ))
                        }),
                )
            })
    }
}

// Player bar --------------------------------------------------------------------------------

impl LibraryWindow {
    fn render_player_bar(
        &self,
        theme: &Theme,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let show_quality = self.settings.read(cx).value.show_quality;
        // Another device is playing Spotify: the bar shows it and controls it.
        let remote = playback
            .controls_remote()
            .then(crate::spotify::connect::in_charge)
            .flatten();
        let now = playback.now().filter(|_| remote.is_none());
        let remote_total = remote
            .as_ref()
            .map(|(_, n)| Duration::from_millis(n.duration_ms.max(0) as u64));
        let total = remote_total.or_else(|| now.and_then(|n| n.duration));
        let fraction = match (self.drag, &remote) {
            (Drag::Seek(at), _) => at,
            (_, Some((_, n))) if n.duration_ms > 0 => {
                (n.position_now_ms() as f32 / n.duration_ms as f32).clamp(0., 1.)
            }
            _ => playback.progress(),
        };
        let position = match (self.drag, total, &remote) {
            (Drag::Seek(at), Some(total), _) => total.mul_f32(at),
            (_, _, Some((_, n))) => Duration::from_millis(n.position_now_ms().max(0) as u64),
            _ => playback.position(),
        };
        let paused = match &remote {
            Some((_, n)) => n.paused,
            None => playback.is_paused(),
        };
        let volume = match &remote {
            Some((d, _)) => d.volume,
            None if playback.is_muted() => 0.0,
            None => playback.volume(),
        };
        let shuffle_on = match &remote {
            Some((_, n)) => n.shuffle,
            None => playback.is_shuffled(),
        };
        let remote_track = remote.as_ref().and_then(|(d, n)| {
            let id = n.track.clone()?;
            crate::spotify::ensure_track_known(&id);
            let path = crate::spotify::track_path(&id);
            let info = crate::spotify::describe(&path);
            Some((d.name.clone(), path, info))
        });
        let remote_on = remote.is_some();
        let shuffle_color = if shuffle_on {
            theme.accent_text
        } else {
            theme.muted
        };
        let (repeat_icon, repeat_color) = match playback.repeat() {
            Repeat::Off => ("repeat", theme.muted),
            Repeat::All => ("repeat", theme.accent_text),
            Repeat::One => ("repeat-one", theme.accent_text),
        };
        let mut remote_cover: Option<PathBuf> = None;
        let (title, artist, cover_image, quality, path) =
            if let Some((device, path, info)) = remote_track {
                remote_cover = info.as_ref().and_then(|i| i.cover.clone());
                (
                    info.as_ref()
                        .map(|i| i.title.clone())
                        .unwrap_or_else(|| "Spotify".into()),
                    SharedString::from(match info.as_ref() {
                        Some(i) => format!("{} · su {device}", i.artist),
                        None => format!("In riproduzione su {device}"),
                    }),
                    None,
                    None,
                    Some(path),
                )
            } else if let Some((device, _)) = remote.as_ref() {
                (
                    "Spotify".into(),
                    SharedString::from(format!("In riproduzione su {}", device.name)),
                    None,
                    None,
                    None,
                )
            } else {
                match now {
                    Some(n) => (
                        n.title.clone(),
                        {
                            let artist = n.artist.clone().unwrap_or_else(|| n.subtitle.clone());
                            // As in the design: "Artista · da Spotify".
                            if playback.is_loading() {
                                SharedString::from(format!("{artist} · caricamento…"))
                            } else if crate::spotify::is_spotify(&n.path) {
                                SharedString::from(format!("{artist} · da Spotify"))
                            } else {
                                artist
                            }
                        },
                        n.cover.clone(),
                        Some(n.quality.clone()),
                        Some(n.path.clone()),
                    ),
                    None => ("Nessun brano".into(), "".into(), None, None, None),
                }
            };
        let favorite = path
            .as_ref()
            .is_some_and(|p| self.playlists.read(cx).is_favorite(p));
        let error = playback.error().filter(|_| !remote_on);
        let seek = cx.entity().downgrade();
        let vol = cx.entity().downgrade();
        let lyrics_on = self.page == Page::NowPlaying;
        let queue_on = self.queue_open;
        let control = |id: &'static str,
                       name: &'static str,
                       size: f32,
                       color: gpui::Rgba,
                       action: Box<dyn gpui::Action>| {
            div()
                .id(id)
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(|d| d.bg(theme.hover))
                .child(icon(name, size, color))
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
        };
        // Lit while the equalizer window is open.
        let eq_on = crate::windows::equalizer_is_open(cx);
        let toggle = |id: &'static str, name: &'static str, on: bool| {
            div()
                .id(id)
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .when(on, |d| d.bg(theme.accent_soft))
                .hover(|d| d.bg(theme.hover))
                .child(icon(
                    name,
                    15.,
                    if on { theme.accent_text } else { theme.muted },
                ))
        };

        div()
            .h(px(PLAYER_BAR_HEIGHT))
            .flex_none()
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(20.))
            .bg(theme.bar)
            .border_t_1()
            .border_color(theme.hairline)
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                let delta = event.delta;
                this.playback.update(cx, |p, cx| p.wheel_volume(delta, cx));
            }))
            // Now playing: the cover opens "In riproduzione", the title the album.
            .child(
                div()
                    .w(gpui::relative(if compact { 0.32 } else { 0.28 }))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .id("bar-cover")
                            .size(px(50.))
                            .flex_none()
                            .rounded(px(6.))
                            .overflow_hidden()
                            .cursor_pointer()
                            .map(|d| match (cover_image, remote_cover) {
                                (Some(image), _) => {
                                    d.child(img(image).size_full().object_fit(ObjectFit::Cover))
                                }
                                (None, Some(file)) => {
                                    d.child(img(file).size_full().object_fit(ObjectFit::Cover))
                                }
                                (None, None) => d.child(parts::cover(None, Some(50.), 6., theme)),
                            })
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if this.page == Page::NowPlaying {
                                    this.back(cx)
                                } else {
                                    this.go(Page::NowPlaying, cx)
                                }
                            })),
                    )
                    .child(
                        div()
                            .id("bar-title")
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .cursor_pointer()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.muted)
                                    .truncate()
                                    .child(match error {
                                        Some(error) => error,
                                        None => artist,
                                    }),
                            )
                            .when_some(quality.filter(|_| show_quality), |d, q| {
                                d.child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.accent_text)
                                        .child(q),
                                )
                            })
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if let Some(album) = this.playing_album(cx) {
                                    this.go(Page::Album(album), cx);
                                }
                            })),
                    )
                    .when_some(path, |d, path| {
                        d.child(
                            div()
                                .id("bar-heart")
                                .size(px(32.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .cursor_pointer()
                                .hover(|d| d.bg(theme.hover))
                                .child(icon(
                                    if favorite { "heart-filled" } else { "heart" },
                                    16.,
                                    if favorite {
                                        theme.accent_text
                                    } else {
                                        theme.muted
                                    },
                                ))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    let path = path.clone();
                                    this.playlists
                                        .update(cx, |l, cx| l.toggle_favorite(&path, cx));
                                })),
                        )
                    }),
            )
            // Controls and progress.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(control(
                                "bar-shuffle",
                                "shuffle",
                                15.,
                                shuffle_color,
                                Box::new(ToggleShuffle),
                            ))
                            .child(control(
                                "bar-previous",
                                "previous",
                                17.,
                                theme.text,
                                Box::new(Previous),
                            ))
                            .child(
                                div()
                                    .id("bar-play")
                                    .size(px(36.))
                                    .rounded_full()
                                    .bg(theme.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .child(icon(
                                        if paused { "play" } else { "pause" },
                                        15.,
                                        theme.on_accent,
                                    ))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(TogglePlay), cx)
                                    }),
                            )
                            .child(control("bar-next", "next", 17., theme.text, Box::new(Next)))
                            .child(control(
                                "bar-repeat",
                                repeat_icon,
                                15.,
                                repeat_color,
                                Box::new(CycleRepeat),
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .max_w(px(520.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .text_size(px(11.))
                            .text_color(theme.muted)
                            .child(
                                div()
                                    .w(px(36.))
                                    .flex()
                                    .justify_end()
                                    .child(format_time(position)),
                            )
                            .child(
                                div().flex_1().child(slider(
                                    "bar-progress",
                                    matches!(self.drag, Drag::Seek(_)),
                                    div()
                                        .h(px(16.))
                                        .flex()
                                        .items_center()
                                        .child(knob_bar(fraction, theme)),
                                    move |event, _, cx| {
                                        let _ =
                                            seek.update(cx, |this, cx| this.slide_seek(event, cx));
                                    },
                                )),
                            )
                            .child(
                                div()
                                    .w(px(36.))
                                    .child(total.map(format_time).unwrap_or_else(|| "–:––".into())),
                            ),
                    ),
            )
            // Mini player, equalizer, lyrics, queue and volume.
            .child(
                div()
                    .w(gpui::relative(if compact { 0.26 } else { 0.3 }))
                    .pr(px(16.))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("bar-mini")
                            .size(px(36.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|d| d.bg(theme.hover))
                            .child(icon("minimize", 17., theme.text))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(ToggleLibrary), cx)
                            }),
                    )
                    .child(
                        toggle("bar-eq", "eq", eq_on)
                            .on_click(|_, _, cx| cx.defer(crate::windows::toggle_equalizer)),
                    )
                    .child(toggle("bar-lyrics", "mic", lyrics_on).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            if this.page == Page::NowPlaying {
                                this.back(cx)
                            } else {
                                this.go(Page::NowPlaying, cx)
                            }
                        },
                    )))
                    .child(
                        toggle("bar-devices", "devices", remote_on).on_click(cx.listener(
                            |this, event: &ClickEvent, _, cx| {
                                this.devices_menu(event.position(), cx);
                            },
                        )),
                    )
                    .child(toggle("bar-queue", "queue", queue_on).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.queue_open = !this.queue_open;
                            cx.notify();
                        },
                    )))
                    .child(control(
                        "bar-mute",
                        if volume == 0.0 {
                            "volume-off"
                        } else {
                            "volume"
                        },
                        15.,
                        theme.muted,
                        Box::new(ToggleMute),
                    ))
                    .child(
                        div().w(px(if compact { 70. } else { 96. })).child(slider(
                            "bar-volume",
                            self.drag == Drag::Volume,
                            div()
                                .h(px(16.))
                                .flex()
                                .items_center()
                                .child(knob_bar(volume, theme)),
                            move |event, _, cx| {
                                let _ = vol.update(cx, |this, cx| this.slide_volume(event, cx));
                            },
                        )),
                    ),
            )
    }
}
