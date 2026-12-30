//! The library, where LumiFi opens, as in the approved design: a header that is also the window's
//! title bar (logo, search, mini player, settings, window buttons), the sidebar, the pages, an
//! optional queue on the right, and a Spotify-style player bar along the bottom.

pub(crate) mod autoscroll;
mod devices_menu;
pub(crate) mod glow;
mod home_page;
mod jam_panel;
mod overlays;
mod pages;
pub(crate) mod parts;
pub(crate) mod queue_list;
mod queue_panel;
mod search_suggest;
mod sidebar;
mod soloist_guide;
mod sp_editor;
mod spotify_nav;
mod spotify_pages;

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::zoom::px;
use gpui::{
    App, ClickEvent, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseUpEvent, ObjectFit, ParentElement, Pixels, Point, Render,
    ScrollHandle, ScrollWheelEvent, SharedString, StatefulInteractiveElement, Styled, StyledImage,
    UniformListScrollHandle, Window, div, img, prelude::*,
};
use lumifi_engine::format_time;

use crate::actions::*;
use crate::library::{Library, library};
use crate::lyrics::{LyricsModel, lyrics};
use crate::platform;
use crate::playback::{Playback, playback};
use crate::playlists::{Playlists, playlists};
use crate::queue::Repeat;
use crate::settings::{SettingsModel, settings};
use crate::settings_page::{BackToLibrary, Section, SettingsPage};
use crate::text_input::{InputEvent, TextInput};
use crate::theme::Theme;
use crate::updates::{Updates, updates};
use crate::widgets::{SlideEvent, icon, logo, slider};
use parts::{Menu, MenuItem, knob_bar, thousands};

const HEADER_HEIGHT: f32 = 52.0;
const SIDEBAR_WIDTH: f32 = 232.0;
/// Below this window width the sidebar shows icons only and the album column goes away.
const COMPACT_WIDTH: f32 = 960.0;
const SIDEBAR_COMPACT: f32 = 64.0;
const CONTENT_PAD: f32 = 28.0;
const PLAYER_BAR_HEIGHT: f32 = 76.0;
/// The cover's colours on the player bar: how strong at the ends, before white's boost (which
/// every colour gets on the bar, see `bar_alpha`).
const BAR_GLOW_ALPHA: f32 = 0.5;
/// How far white reaches on the bar (a fraction of its width), and where its inner layers end
/// (a fraction of that): higher holds the full white longer before it fades.
const BAR_WHITE_REACH: f32 = 0.44;
const BAR_WHITE_HOLD: f32 = 0.6;

/// A section of the search results shown in full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMore {
    Tracks,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// The computer's tracks.
    Tracks,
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
    /// A Spotify user's profile, by username.
    SpUser(String),
    /// Who follows a user (false) or whom they follow (true).
    SpPeople(String, bool),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    Volume,
    Seek(f32),
}

pub struct LibraryWindow {
    /// The colour of the cover playing, dissolving between songs.
    glow_fade: glow::Fade,
    /// The cover's two colours on the player bar, left and right, dissolving between songs.
    bar_glow: [crate::mini_player::StripGlow; 2],
    /// The library's folders as a tree, for the sidebar (rebuilt when the library changes).
    folder_tree: spotify_nav::FolderTree,
    /// The field that filters the "Playlist Spotify" page.
    sp_filter: Entity<TextInput>,
    /// The search field of the menu's list of playlists.
    pick_filter: Entity<TextInput>,
    pick_scroll: ScrollHandle,
    /// The window's size and zoom at the last frame (for placing the list beside the menu).
    window_now: (f32, f32, f32),
    /// The Jam tab's code field.
    jam_code: Entity<TextInput>,
    /// What the guide to Soloist keeps while it is open.
    guide: soloist_guide::Guide,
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
    /// The quick results under the search field are showing.
    suggest_open: bool,
    drag: Drag,
    albums_scroll: UniformListScrollHandle,
    user_scroll: ScrollHandle,
    /// The player bar's fade, worked out for these colours and this size.
    bar_fade: glow::FadeCache,
    artists_scroll: UniformListScrollHandle,
    tracks_scroll: UniformListScrollHandle,
    queue_scroll: UniformListScrollHandle,
    /// A playlist's or folder's tracks.
    list_scroll: UniformListScrollHandle,
    lyrics_scroll: ScrollHandle,
    home_scroll: ScrollHandle,
    last_lyric_line: Option<usize>,
    /// What the Mac's title bar was last dressed in: colour, look, full screen or not.
    title_bar: Option<(gpui::Rgba, Option<bool>, bool)>,
    /// The title last given to the window (the playing track, for the taskbar).
    window_title: String,
    search: Entity<TextInput>,
    settings_page: Entity<SettingsPage>,
    queue_open: bool,
    /// The Jam's small panel, over the player bar.
    jam_open: bool,
    /// In it, what the others may do is unfolded.
    jam_rules: bool,
    /// The queue's left edge is being dragged.
    resizing_queue: bool,
    autoscroll: autoscroll::Autoscroll,
    smooth: autoscroll::Smooth,
    /// The queue's width as last drawn (the setting, kept within what the window allows).
    queue_width_now: f32,
    menu: Option<Menu>,
    /// A playlist being renamed, with its name field.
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
        crate::taskbar::install(window, cx);
        let playback = playback(cx);
        let library = library(cx);
        let settings = settings(cx);
        let playlists = playlists(cx);
        let lyrics = lyrics(cx);
        let updates = updates(cx);
        let spotify = crate::spotify::spotify(cx);
        // Spotify comes first when it is in use.
        let start_page = Page::Home;
        let search =
            cx.new(|cx| TextInput::new(crate::i18n::t("Cerca brani, playlist, artisti"), cx));
        let sp_filter = cx.new(|cx| TextInput::new(crate::i18n::t("Cerca tra le playlist"), cx));
        let pick_filter = cx.new(|cx| TextInput::new(crate::i18n::t("Cerca una playlist"), cx));
        let jam_code = cx.new(|cx| {
            TextInput::new(
                crate::tr!(
                    "Codice, es. XDKDZ8",
                    "Code, e.g. XDKDZ8",
                    "Código, ex. XDKDZ8",
                    "Code, ex. XDKDZ8",
                    "Code, z. B. XDKDZ8",
                    "Código, p. ej. XDKDZ8"
                ),
                cx,
            )
        });
        let guide = soloist_guide::Guide::new(cx);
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
        let mut subscriptions = vec![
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
                    && this.page == Page::Tracks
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
            cx.subscribe(guide.field(), Self::on_guide_field),
            cx.subscribe(&sp_filter, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&pick_filter, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Cancel) {
                    this.close_menu(cx);
                }
                cx.notify()
            }),
            cx.subscribe(&jam_code, |_, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Submit)
                    && let Some(jam) = crate::jam::jam(cx)
                {
                    let code = field.read(cx).text().to_owned();
                    jam.update(cx, |j, cx| j.join(&code, cx));
                }
            }),
            cx.subscribe(&settings_page, |this, _, _: &BackToLibrary, cx| {
                this.back(cx);
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        if let Some(jam) = crate::jam::jam(cx) {
            subscriptions.push(cx.observe(&jam, |_, _, cx| cx.notify()));
        }
        let mut this = Self {
            folder_tree: spotify_nav::FolderTree::default(),
            glow_fade: glow::Fade::default(),
            bar_glow: Default::default(),
            sp_editor: None,
            sp_filter,
            pick_filter,
            pick_scroll: ScrollHandle::new(),
            window_now: (0., 0., 1.),
            jam_code,
            guide,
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
            suggest_open: false,
            drag: Drag::None,
            home_scroll: ScrollHandle::new(),
            albums_scroll: UniformListScrollHandle::new(),
            user_scroll: ScrollHandle::new(),
            bar_fade: glow::FadeCache::default(),
            artists_scroll: UniformListScrollHandle::new(),
            tracks_scroll: UniformListScrollHandle::new(),
            queue_scroll: UniformListScrollHandle::new(),
            list_scroll: UniformListScrollHandle::new(),
            lyrics_scroll: ScrollHandle::new(),
            last_lyric_line: None,
            title_bar: None,
            window_title: String::new(),
            search,
            settings_page,
            queue_open: false,
            jam_open: false,
            jam_rules: false,
            resizing_queue: false,
            autoscroll: Default::default(),
            smooth: Default::default(),
            queue_width_now: 320.0,
            selection: Vec::new(),
            select_anchor: None,
            menu: None,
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
            None => crate::i18n::t("LumiFi").to_owned(),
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
            // The results too: back from an artist found there returns to them.
            self.history.push(previous);
            self.suggest_open = false;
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
        self.page = self.history.pop().unwrap_or(Page::Home);
        cx.notify();
    }

    pub fn show_settings(&mut self, section: Option<Section>, cx: &mut Context<Self>) {
        if let Some(section) = section {
            self.settings_page.update(cx, |p, cx| p.show(section, cx));
        }
        self.go(Page::Settings, cx);
    }

    pub fn show_jam(&mut self, cx: &mut Context<Self>) {
        self.jam_open = true;
        cx.notify();
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.search.read(cx).focus_handle_ref().clone();
        window.focus(&focus);
        self.search.update(cx, |s, cx| s.select_all_text(cx));
        self.open_suggest(cx);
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
                if self.page == Page::Search {
                    // On the results page they follow what is typed.
                    if empty {
                        self.back(cx);
                    }
                } else {
                    // Elsewhere: the quick results under the field.
                    self.open_suggest(cx);
                }
                cx.notify();
            }
            InputEvent::Submit => {
                // Enter opens every result.
                if !input.read(cx).text().trim().is_empty() {
                    self.show_all_results(cx);
                }
            }
            InputEvent::Cancel => {
                self.suggest_open = false;
                input.update(cx, |i, cx| i.set_text("", cx));
                window.focus(&self.body_focus);
            }
        }
    }

    // Playing ---------------------------------------------------------------------------------

    fn play_paths(
        &mut self,
        paths: Vec<PathBuf>,
        start: usize,
        shuffle: bool,
        cx: &mut Context<Self>,
    ) {
        // Played from a Spotify playlist's page: it becomes the most recent.
        if let Page::SpPlaylist(id) = &self.page {
            crate::spotify::note_played(id);
        }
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

    /// A click on a track of a list: from that track, shuffle staying as it is.
    pub(super) fn play_from(&mut self, paths: Vec<PathBuf>, start: usize, cx: &mut Context<Self>) {
        let shuffle = self.playback.read(cx).is_shuffled();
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

    // Menus -----------------------------------------------------------------------------------

    fn open_menu(&mut self, position: Point<Pixels>, items: Vec<MenuItem>, cx: &mut Context<Self>) {
        self.menu = Some(Menu {
            position,
            items,
            pick: None,
            pick_open: false,
        });
        cx.notify();
    }

    /// Opens the list of playlists beside the menu, its search field ready to type in.
    fn open_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        if menu.pick_open || menu.pick.is_none() {
            return;
        }
        menu.pick_open = true;
        self.pick_filter.update(cx, |f, cx| f.set_text("", cx));
        self.pick_scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        let focus = self.pick_filter.read(cx).focus_handle_ref().clone();
        window.focus(&focus);
        cx.notify();
    }

    fn close_pick(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.as_mut()
            && menu.pick_open
        {
            menu.pick_open = false;
            cx.notify();
        }
    }

    /// The Spotify playlists songs can be added to, most used first (then the pinned ones,
    /// then as in the library), those matching what is typed.
    fn pick_lists(
        &self,
        leave_out: Option<&str>,
        cx: &App,
    ) -> Vec<(String, String, Option<String>)> {
        let value = &self.settings.read(cx).value;
        let (uses, pins) = (&value.playlist_use, &value.spotify_pins);
        let filter = crate::library::fold(self.pick_filter.read(cx).text());
        let mut lists: Vec<(String, String, Option<String>)> = crate::spotify::catalog()
            .read()
            .map(|c| {
                c.playlists
                    .iter()
                    .filter(|p| p.editable && Some(p.id.as_str()) != leave_out)
                    .filter(|p| {
                        filter.is_empty() || crate::library::fold(&p.name).contains(&filter)
                    })
                    .map(|p| (p.id.clone(), p.name.clone(), p.image.clone()))
                    .collect()
            })
            .unwrap_or_default();
        // A stable sort: equal ones keep the library's order.
        lists.sort_by_key(|(id, _, _)| {
            (
                std::cmp::Reverse(uses.get(id).copied().unwrap_or(0)),
                pins.iter().position(|p| p == id).unwrap_or(usize::MAX),
            )
        });
        lists
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// Right-click on one or more tracks. `in_playlist`: the playlist page they are shown on.
    /// The track heard and whether it plays: on another device when Spotify Connect is in
    /// charge, otherwise here.
    pub(super) fn heard(&self, cx: &App) -> (Option<PathBuf>, bool) {
        if let Some((_, now)) = crate::spotify::connect::in_charge()
            && let Some(id) = now.track.as_deref()
        {
            return (Some(crate::spotify::track_path(id)), !now.paused);
        }
        let p = self.playback.read(cx);
        (p.current_path().map(|p| p.to_path_buf()), !p.is_paused())
    }

    pub(super) fn track_menu(
        &mut self,
        paths: Vec<PathBuf>,
        position: Point<Pixels>,
        in_playlist: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let mut items = Vec::new();
        let p = paths.clone();
        let first_label: SharedString = if paths.len() > 1 {
            crate::tr!(
                "Riproduci dopo · {} brani",
                "Play next · {} songs",
                "Tocar a seguir · {} músicas",
                "Lire ensuite · {} titres",
                "Als Nächstes spielen · {} Songs",
                "Reproducir a continuación · {} canciones",
                paths.len()
            )
            .into()
        } else {
            crate::i18n::t("Riproduci dopo").into()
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
            crate::i18n::t("Aggiungi alla coda"),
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
        // The favourites are Spotify's liked songs.
        if all_spotify {
            items.push(
                MenuItem::new(
                    if favorite {
                        crate::i18n::t("Togli da Brani che ti piacciono")
                    } else {
                        crate::i18n::t("Aggiungi a Brani che ti piacciono")
                    },
                    Some("heart"),
                    move |this, _, cx| {
                        let p = p.clone();
                        this.playlists.update(cx, |l, cx| {
                            for path in &p {
                                if l.is_favorite(path) == favorite {
                                    l.toggle_favorite(path, cx);
                                }
                            }
                        });
                    },
                )
                .separated(),
            );
        }
        // Spotify's radio for one song.
        if let Some(track) = single
            .as_deref()
            .and_then(crate::spotify::track_id)
            .map(str::to_owned)
        {
            items.push(MenuItem::new(
                crate::i18n::t("Avvia la radio del brano"),
                Some("waves"),
                move |this, _, cx| this.start_radio(track.clone(), cx),
            ));
        }
        // Spotify's playlists: one row, the list opens beside the menu.
        if all_spotify {
            items.push(
                MenuItem::new(
                    crate::i18n::t("Aggiungi a playlist"),
                    Some("playlist"),
                    |this, window, cx| this.open_pick(window, cx),
                )
                .opens_pick()
                .separated(),
            );
        }
        let pick = all_spotify.then(|| (paths.clone(), in_playlist.clone()));
        if let Some(list) = in_playlist {
            let p = paths.clone();
            items.push(
                MenuItem::new(
                    crate::i18n::t("Togli da questa playlist"),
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
                        MenuItem::new(
                            crate::i18n::t("Vai all'album"),
                            Some("album"),
                            move |this, _, cx| this.go(Page::SpAlbum(album.clone()), cx),
                        )
                        .separated(),
                    );
                    first = false;
                }
                if let Some(artist) = track.artist_ids.first().filter(|a| !a.is_empty()) {
                    let artist = artist.clone();
                    let item = MenuItem::new(
                        crate::i18n::t("Vai all'artista"),
                        Some("artist"),
                        move |this, _, cx| this.go(Page::SpArtist(artist.clone()), cx),
                    );
                    items.push(if first { item.separated() } else { item });
                }
            }
        }
        self.open_menu(position, items, cx);
        if let Some(menu) = self.menu.as_mut() {
            menu.pick = pick;
        }
    }
}

impl Render for LibraryWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::frames::begin();
        autoscroll::new_frame();
        // The zoom: every size in the library is in rems.
        let zoom = settings(cx).read(cx).value.zoom.clamp(0.5, 2.0);
        window.set_rem_size(gpui::px(16.0 * zoom));
        self.queue_width_now = self.queue_width(cx);
        let size = window.viewport_size();
        self.window_now = (f32::from(size.width), f32::from(size.height), zoom);
        // Synced lyrics move with the music: the clock ticks faster while they show.
        self.playback
            .read(cx)
            .set_fine_clock(self.page == Page::NowPlaying);
        let theme = Theme::current(window, cx);
        // The cover's colours on the bar, as on the strip: one from the left, one from the right
        // (unless switched off in the settings).
        let (bar_colour, level) = {
            let value = &settings(cx).read(cx).value;
            // Kept on by itself, with nothing behind the library: as strong as normal.
            let level = if value.glow_level() == 0 {
                2
            } else {
                value.cover_glow
            };
            (
                value.bar_colour && !value.performance,
                glow::edge_level(level),
            )
        };
        let colours = bar_colour
            .then(|| glow::playing(&self.playback, cx))
            .flatten()
            .and_then(|(path, cover)| {
                glow::colours(glow::key_of(&path), move || cover.bytes.clone())
            });
        let bar_glow = [0, 1].map(|side| {
            let wanted = colours.map(|c| gpui::Rgba::from(c[side]));
            self.bar_glow[side]
                .at(wanted, window)
                .map(|(colour, strength)| (colour, strength * level))
        });
        let compact = crate::zoom::width(window) < COMPACT_WIDTH;
        let look = (self.settings.read(cx).value.theme != crate::theme::ThemeMode::System)
            .then_some(theme.dark);
        let title_bar = Some((theme.ground, look, window.is_fullscreen()));
        if self.title_bar != title_bar {
            self.title_bar = title_bar;
            platform::dress_title_bar(window, theme.ground, look, cx);
        }
        // The search field follows the theme.
        for field in [
            &self.search,
            &self.sp_filter,
            &self.pick_filter,
            &self.jam_code,
            self.guide.field(),
        ] {
            field.update(cx, |input, _| {
                input.placeholder_color = theme.faint.into();
                input.cursor_color = theme.accent.into();
                input.selection_color = theme.accent_soft.into();
            });
        }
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
                Page::Tracks => self.render_tracks(&theme, compact, cx),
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
                Page::SpUser(id) => self.render_sp_user(&id, &theme, compact, window, cx),
                Page::SpPeople(id, following) => {
                    self.render_sp_people(&id, following, &theme, compact, window, cx)
                }
            };
            crate::frames::mark("page");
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
        crate::frames::mark("sidebar");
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
            // The wheel pressed scrolls the page under the mouse.
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.autoscroll_down(e, window, cx)
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, e: &MouseUpEvent, _, cx| this.autoscroll_up(e, cx)),
            )
            .on_mouse_move(
                cx.listener(|this, e: &gpui::MouseMoveEvent, _, _| this.autoscroll_move(e)),
            )
            .when(self.autoscroll.on(), |d| {
                d.cursor(gpui::CursorStyle::ResizeUpDown)
                    .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, _, cx| {
                        if e.button != MouseButton::Middle {
                            this.stop_autoscroll(cx);
                            cx.stop_propagation();
                        }
                    }))
            })
            .children(self.render_autoscroll(&theme))
            .children(crate::zoom::badge(window, &theme))
            .child(
                gpui::canvas(|_, _, _| {}, {
                    let this = cx.entity().downgrade();
                    move |_, _, window, _| {
                        crate::zoom::listen_for_wheel(window);
                        // The mouse wheel glides instead of jumping.
                        let this = this.clone();
                        window.on_mouse_event(move |e: &ScrollWheelEvent, phase, window, cx| {
                            if phase != gpui::DispatchPhase::Capture {
                                return;
                            }
                            let taken = this
                                .update(cx, |this, cx| this.smooth_wheel(e, window, cx))
                                .unwrap_or(false);
                            if taken {
                                cx.stop_propagation();
                            }
                        });
                    }
                })
                .absolute()
                .size_0(),
            )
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
                            s.notify_user(
                                crate::tr!(
                                    "Tema non installato: {error:#}",
                                    "Theme not installed: {error:#}",
                                    "Tema não instalado: {error:#}",
                                    "Thème non installé : {error:#}",
                                    "Theme nicht installiert: {error:#}",
                                    "Tema no instalado: {error:#}"
                                ),
                                cx,
                            )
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
                        let width = (crate::zoom::width(window)
                            - f32::from(e.position.x) / crate::zoom::factor(window))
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
            // The colour of the cover playing, behind everything.
            .children(self.glow(&theme, window, cx))
            .child(self.render_header(&theme, window, cx))
            .child(
                div()
                    .id("library-body")
                    .key_context(PLAYER_CONTEXT)
                    .track_focus(&self.body_focus)
                    .on_action(cx.listener(|this, _: &ToggleQueue, _, cx| {
                        this.queue_open = !this.queue_open;
                        cx.notify();
                    }))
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
            .child({
                let fade = self.bar_fade(bar_glow, &theme, window, cx);
                self.render_player_bar(&theme, bar_glow, fade, window, cx)
            })
            .when(self.jam_open, |d| {
                d.children(self.render_jam(&theme, window, cx))
            })
            .children(self.render_overlays(&theme, cx))
            .children(crate::frames::end())
    }
}

impl LibraryWindow {
    fn glow(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let level = settings(cx).read(cx).value.glow_level();
        let strength = glow::strength(level, theme.dark);
        let now = glow::playing(&self.playback, cx);
        self.glow_fade.under = Some(theme.ground);
        self.glow_fade.layers(now, strength, window)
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
        let search_width = (crate::zoom::width(window) - 2.0 * right_side).clamp(180., 420.);
        let suggest = self.render_suggest(search_width, theme, cx);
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
                .child(crate::i18n::t("Libreria"))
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
                        .child(crate::i18n::t("LumiFi")),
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
                    .child(div().flex_none().w(px(if !cfg!(target_os = "macos") {
                        16.
                    } else if window.is_fullscreen() {
                        // No window buttons there: the logo goes to the edge.
                        14.
                    } else {
                        80.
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
                            .child(crate::i18n::t("Impostazioni"))
                    })
                    .when(!in_settings, |d| {
                        d.child(
                            div()
                                .id("search-box")
                                .w_full()
                                .h(px(34.))
                                .px(px(14.))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .rounded(px(17.))
                                // Solid enough to read on any cover colour behind it.
                                .bg(gpui::Rgba {
                                    a: 0.94,
                                    ..theme.raised
                                })
                                .border_1()
                                .border_color(theme.hairline)
                                .text_size(px(13.))
                                .child(icon("search", 14., theme.muted))
                                .child(div().flex_1().min_w_0().child(self.search.clone()))
                                .on_mouse_down(MouseButton::Left, stop)
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.focus_search(window, cx)
                                })),
                        )
                        // The quick results, over the page.
                        .when_some(suggest, |d, suggest| {
                            d.relative().child(
                                div()
                                    .absolute()
                                    .top(px(40.))
                                    .left(px(0.))
                                    .child(gpui::deferred(suggest).with_priority(1)),
                            )
                        })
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
                                .child(crate::i18n::t("Aggiorna"))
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
                    // With the row's gap, the gear ends where the player bar does.
                    .when(cfg!(target_os = "macos"), |d| {
                        d.child(div().flex_none().w(px(2.)))
                    }),
            )
    }
}

// Player bar --------------------------------------------------------------------------------

impl LibraryWindow {
    fn render_player_bar(
        &self,
        theme: &Theme,
        glow: [Option<(gpui::Rgba, f32)>; 2],
        fade: Option<std::sync::Arc<gpui::RenderImage>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = crate::zoom::width(window);
        // A little before the rest of the library: the buttons need the room.
        let compact = width < 1000.;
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
        // "1:03:57" needs more room than "3:57"; both ends the same, for the middle to stay there.
        let time_width = if total.is_some_and(|t| t.as_secs() >= 3600) {
            50.
        } else {
            36.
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
                        .unwrap_or_else(|| crate::i18n::t("Spotify").into()),
                    SharedString::from(match info.as_ref() {
                        Some(i) => crate::tr!(
                            "{} · su {device}",
                            "{} · on {device}",
                            "{} · em {device}",
                            "{} · sur {device}",
                            "{} · auf {device}",
                            "{} · en {device}",
                            i.artist
                        ),
                        None => crate::tr!(
                            "In riproduzione su {device}",
                            "Playing on {device}",
                            "Tocando em {device}",
                            "En lecture sur {device}",
                            "Läuft auf {device}",
                            "Sonando en {device}"
                        ),
                    }),
                    None,
                    None,
                    Some(path),
                )
            } else if let Some((device, _)) = remote.as_ref() {
                (
                    crate::i18n::t("Spotify").into(),
                    SharedString::from(crate::tr!(
                        "In riproduzione su {}",
                        "Playing on {}",
                        "Tocando em {}",
                        "En lecture sur {}",
                        "Läuft auf {}",
                        "Sonando en {}",
                        device.name
                    )),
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
                                SharedString::from(crate::tr!(
                                    "{artist} · caricamento…",
                                    "{artist} · loading…",
                                    "{artist} · carregando…",
                                    "{artist} · chargement…",
                                    "{artist} · wird geladen …",
                                    "{artist} · cargando…"
                                ))
                            } else if crate::spotify::is_spotify(&n.path) {
                                SharedString::from(crate::tr!(
                                    "{artist} · da Spotify",
                                    "{artist} · from Spotify",
                                    "{artist} · do Spotify",
                                    "{artist} · de Spotify",
                                    "{artist} · von Spotify",
                                    "{artist} · de Spotify"
                                ))
                            } else {
                                artist
                            }
                        },
                        n.cover.clone(),
                        Some(n.quality.clone()),
                        Some(n.path.clone()),
                    ),
                    None => (
                        crate::i18n::t("Nessun brano").into(),
                        "".into(),
                        None,
                        None,
                        None,
                    ),
                }
            };
        // The album the title opens: of the track heard, here or on another device.
        let title_path = path.clone();
        let menu_path = path.clone();
        // Each artist under the title opens its page.
        let bar_artists = path.as_deref().and_then(crate::spotify::artists_of);
        let favorite = path
            .as_ref()
            .is_some_and(|p| self.playlists.read(cx).is_favorite(p));
        let error = playback.error().filter(|_| !remote_on);
        let seek = cx.entity().downgrade();
        let vol = cx.entity().downgrade();
        let lyrics_on = self.page == Page::NowPlaying;
        let (jam_on, queue_on) = (self.jam_open, self.queue_open);
        let in_jam =
            crate::jam::jam(cx).is_some_and(|j| j.read(cx).status == crate::jam::Status::On);
        // The accent dot under shuffle and repeat while they are on, as in Spotify.
        let accent_dot = theme.accent;
        let on_dot = move || {
            div()
                .absolute()
                .bottom(px(0.))
                .left(px(14.))
                .size(px(4.))
                .rounded_full()
                .bg(accent_dot)
        };
        let repeat_on = playback.repeat() != Repeat::Off;
        // Dark text and icons on a side where the cover's white is drawn strong.
        // Every colour is drawn as strong as white (see `bar_layers`).
        let ink = |side: Option<(gpui::Rgba, f32)>| match side {
            Some((colour, strength)) => glow::ink_on(theme, colour, bar_alpha(strength)),
            None => *theme,
        };
        let (left, right) = (ink(glow[0]), ink(glow[1]));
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
                .active(|d| d.bg(theme.pressed))
                .child(icon(name, size, color))
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
        };
        // The buttons on the right: a size down while the window is not maximized, so they leave
        // the scene to play and its neighbours.
        let small = compact || !window.is_maximized();
        let (button, glyph) = match (compact, small) {
            (true, _) => (28., 14.),
            (_, true) => (30., 15.),
            _ => (36., 18.),
        };
        // Lit while the equalizer window is open.
        let eq_on = crate::windows::equalizer_is_open(cx);
        let toggle = |id: &'static str, name: &'static str, on: bool| {
            div()
                .id(id)
                .size(px(button))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(|d| d.bg(right.hover))
                .active(|d| d.bg(right.pressed))
                .when(on, |d| d.bg(theme.accent_soft))
                .child(icon(
                    name,
                    glyph,
                    if on { theme.accent_text } else { right.text },
                ))
        };

        // The middle takes what the buttons on the right leave on both sides, so play stays in the
        // centre of the window; below about 860 there is no room for that and the title gives way.
        let room = width - 2. * (14. + 14. + 20.);
        let side = if compact {
            290.
        } else if small {
            362.
        } else {
            398.
        };
        let middle = (room * 0.4).min(room - 2. * side).max(204.);

        // The cover's colours, as on the strip: the first from the left, the second from the
        // right, both gone before the middle.
        let glow_layers: Vec<gpui::AnyElement> = match fade {
            // The fade worked out to the pixel, with no steps.
            Some(picture) => vec![
                img(picture)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(24.))
                    .object_fit(ObjectFit::Fill)
                    .into_any_element(),
            ],
            // While the colours change: the screen's gradients.
            None => bar_layers(glow)
                .into_iter()
                .map(|layer| {
                    let angle = if layer.from_right { 270. } else { 90. };
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(24.))
                        .bg(gpui::linear_gradient(
                            angle,
                            gpui::linear_color_stop(
                                gpui::Rgba {
                                    a: layer.alpha,
                                    ..layer.colour
                                },
                                0.,
                            ),
                            gpui::linear_color_stop(
                                gpui::Rgba {
                                    a: 0.0,
                                    ..layer.colour
                                },
                                layer.end,
                            ),
                        ))
                        .into_any_element()
                })
                .collect(),
        };
        // A pill floating over the library, in the cover's colours.
        div()
            .h(px(PLAYER_BAR_HEIGHT))
            .flex_none()
            .mx(px(14.))
            .mb(px(12.))
            .mt(px(6.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(20.))
            .rounded(px(24.))
            .text_color(theme.text)
            .bg(gpui::Rgba {
                a: if theme.dark { 0.86 } else { 0.9 },
                ..theme.raised
            })
            .shadow(crate::widgets::shadows(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., if theme.dark { 0.45 } else { 0.12 }),
                offset: gpui::point(gpui::px(0.), gpui::px(14.)),
                blur_radius: gpui::px(36.),
                spread_radius: gpui::px(0.),
            }]))
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                let delta = event.delta;
                this.playback.update(cx, |p, cx| p.wheel_volume(delta, cx));
            }))
            .relative()
            .child(autoscroll::own_wheel())
            .children(glow_layers)
            // Now playing: the cover opens "In riproduzione", the title the album.
            .child(
                div()
                    // The two sides share the room equally, so play sits in the middle.
                    .flex_1()
                    .flex_basis(px(0.))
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
                                (Some(image), _) => d.child(
                                    img(image)
                                        .size_full()
                                        .rounded(px(6.))
                                        .object_fit(ObjectFit::Cover),
                                ),
                                (None, Some(file)) => d.child(
                                    img(file)
                                        .size_full()
                                        .rounded(px(6.))
                                        .object_fit(ObjectFit::Cover),
                                ),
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
                            .text_color(left.text)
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
                            .child(match bar_artists.filter(|_| error.is_none()) {
                                Some(artists) => parts::artist_links(
                                    &"bar".into(),
                                    artists,
                                    cx.entity().downgrade(),
                                    &left,
                                )
                                .into_any_element(),
                                None => div()
                                    .text_size(px(12.))
                                    .text_color(left.muted)
                                    .truncate()
                                    .child(match error {
                                        Some(error) => error,
                                        None => artist,
                                    })
                                    .into_any_element(),
                            })
                            .when_some(quality.filter(|_| show_quality), |d, q| {
                                d.child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.accent_text)
                                        .child(q),
                                )
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                // Spotify: the album of the track playing.
                                let album = title_path
                                    .as_deref()
                                    .and_then(crate::spotify::track_id)
                                    .and_then(|id| {
                                        crate::spotify::catalog()
                                            .read()
                                            .ok()?
                                            .tracks
                                            .get(id)
                                            .map(|t| t.album_id.clone())
                                    })
                                    .filter(|a| !a.is_empty());
                                if let Some(album) = album {
                                    this.go(Page::SpAlbum(album), cx);
                                }
                            }))
                            // Right click: the same menu as on a track in a list.
                            .on_mouse_up(
                                MouseButton::Right,
                                cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                                    if let Some(path) = menu_path.clone() {
                                        this.track_menu(vec![path], event.position, None, cx);
                                    }
                                }),
                            ),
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
                                .hover(|d| d.bg(left.hover))
                                .child(icon(
                                    if favorite { "heart-filled" } else { "heart" },
                                    16.,
                                    if favorite {
                                        theme.accent_text
                                    } else {
                                        left.muted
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
                    .w(px(middle))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                control(
                                    "bar-shuffle",
                                    "shuffle",
                                    17.,
                                    shuffle_color,
                                    Box::new(ToggleShuffle),
                                )
                                .relative()
                                .when(shuffle_on, |d| d.child(on_dot())),
                            )
                            .child(control(
                                "bar-previous",
                                "previous",
                                20.,
                                theme.text,
                                Box::new(Previous),
                            ))
                            .child(
                                div()
                                    .id("bar-play")
                                    .size(px(40.))
                                    .rounded_full()
                                    .bg(theme.accent)
                                    .shadow(crate::widgets::accent_halo(theme, 20.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .child(icon(
                                        if paused { "play" } else { "pause" },
                                        19.,
                                        theme.on_accent,
                                    ))
                                    .hover(|d| d.opacity(0.92))
                                    .active(|d| d.opacity(0.75))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(TogglePlay), cx)
                                    }),
                            )
                            .child(control("bar-next", "next", 20., theme.text, Box::new(Next)))
                            .child(
                                control(
                                    "bar-repeat",
                                    repeat_icon,
                                    17.,
                                    repeat_color,
                                    Box::new(CycleRepeat),
                                )
                                .relative()
                                .when(repeat_on, |d| d.child(on_dot())),
                            ),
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
                                    .w(px(time_width))
                                    .flex_none()
                                    .whitespace_nowrap()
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
                                    .w(px(time_width))
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .child(total.map(format_time).unwrap_or_else(|| "–:––".into())),
                            ),
                    ),
            )
            // Mini player, equalizer, lyrics, queue and volume.
            .child(
                div()
                    .flex_1()
                    .flex_basis(px(0.))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(if compact { 2. } else { 4. }))
                    // Together in a pill of their own, the open ones lit.
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(if compact { 0. } else { 2. }))
                            .p(px(3.))
                            .mr(px(if compact { 2. } else { 6. }))
                            .rounded_full()
                            .bg(gpui::Rgba {
                                a: 0.07,
                                ..right.text
                            })
                            .child(
                                toggle("bar-lyrics", "mic", lyrics_on)
                                    .tooltip(|_, cx| {
                                        parts::tip(crate::i18n::t("Testo del brano"), cx)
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
                                toggle("bar-queue", "queue", queue_on)
                                    .tooltip(|_, cx| parts::tip(crate::i18n::t("Coda"), cx))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.queue_open = !this.queue_open;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                toggle("bar-jam", "people", jam_on)
                                    .relative()
                                    // In a jam: a dot, even with the panel closed.
                                    .when(in_jam, |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .top(px(4.))
                                                .right(px(4.))
                                                .size(px(7.))
                                                .rounded_full()
                                                .bg(theme.accent),
                                        )
                                    })
                                    .tooltip(|_, cx| parts::tip("Jam", cx))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.jam_open = !this.jam_open;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                toggle("bar-devices", "devices", remote_on)
                                    .tooltip(|_, cx| parts::tip(crate::i18n::t("Dispositivi"), cx))
                                    .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                                        this.devices_menu(event.position(), cx);
                                    })),
                            )
                            .child(
                                toggle("bar-eq", "eq", eq_on)
                                    .tooltip(|_, cx| {
                                        parts::tip(crate::i18n::t("Equalizzatore"), cx)
                                    })
                                    .on_click(|_, _, cx| {
                                        cx.defer(crate::windows::toggle_equalizer)
                                    }),
                            )
                            .child(
                                toggle("bar-mini", "minimize", false)
                                    .tooltip(|_, cx| parts::tip("Mini player", cx))
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(ToggleLibrary), cx)
                                    }),
                            ),
                    )
                    .child(control(
                        "bar-mute",
                        if volume == 0.0 {
                            "volume-off"
                        } else {
                            "volume"
                        },
                        glyph,
                        right.text,
                        Box::new(ToggleMute),
                    ))
                    .child(
                        div().w(px(if compact { 66. } else { 90. })).child(slider(
                            "bar-volume",
                            self.drag == Drag::Volume,
                            div()
                                .h(px(16.))
                                .flex()
                                .items_center()
                                .child(knob_bar(volume, &right)),
                            move |event, _, cx| {
                                let _ = vol.update(cx, |this, cx| this.slide_volume(event, cx));
                            },
                        )),
                    )
                    // Room at the end. Not padding: that would count as this side's own width.
                    .child(div().flex_none().w(px(if compact { 2. } else { 6. }))),
            )
    }
}

/// How strong a cover's colour is drawn at the bar's ends: as white is, for every colour.
fn bar_alpha(strength: f32) -> f32 {
    glow::edge_drawn(BAR_GLOW_ALPHA, strength)
}

/// The layers of the cover's colours on the player bar: the first colour from the left, the
/// second from the right, each three fades stacked from the edge, ending further and further
/// in: full colour for a while, then a soft fade.
fn bar_layers(glow: [Option<(gpui::Rgba, f32)>; 2]) -> Vec<glow::Layer> {
    let mut layers = Vec::new();
    for (side, glow) in glow.into_iter().enumerate() {
        let Some((colour, strength)) = glow else {
            continue;
        };
        // Every colour as strong as white, with white's curve: full for a while from the edge,
        // then a soft fade (chosen by Leo, 13 Dec).
        layers.extend(glow::edge_layers(
            colour,
            bar_alpha(strength),
            crate::tune::value("white_reach", BAR_WHITE_REACH),
            crate::tune::value("white_hold", BAR_WHITE_HOLD),
            side == 1,
        ));
    }
    layers
}

impl LibraryWindow {
    /// The bar's fade as a picture the size of the bar on screen, once the colours have
    /// settled; `None` meanwhile (the gradients stand in).
    fn bar_fade(
        &mut self,
        glow: [Option<(gpui::Rgba, f32)>; 2],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<std::sync::Arc<gpui::RenderImage>> {
        let scale = window.scale_factor();
        let zoom = f32::from(window.rem_size()) / 16.0;
        let width = (f32::from(window.viewport_size().width) - 28.0 * zoom) * scale;
        let height = PLAYER_BAR_HEIGHT * zoom * scale;
        let (width, height) = (
            width.round().max(0.0) as u32,
            height.round().max(0.0) as u32,
        );
        let layers = bar_layers(glow);
        // Under the bar: its own colour, a little see-through, over the window's (the glow
        // behind is gone by the bottom).
        let a = if theme.dark { 0.86 } else { 0.9 };
        let (r, g) = (theme.raised, theme.ground);
        let under = gpui::Rgba {
            r: r.r * a + g.r * (1.0 - a),
            g: r.g * a + g.g * (1.0 - a),
            b: r.b * a + g.b * (1.0 - a),
            a: 1.0,
        };
        self.bar_fade
            .get(&layers, Some(under), width, height, window, cx)
    }
}
