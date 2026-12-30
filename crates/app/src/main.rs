#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! LumiFi: a small, light music player. It opens on the library; the mini player (a strip or a
//! square) is one shortcut away (⌘L / Ctrl+L).

mod actions;
mod assets;
mod eq_panel;
mod frames;
mod handoff;
mod history;
mod i18n;
mod jam;
mod library;
mod library_window;
mod logfile;
mod lyrics;
mod media_keys;
mod mini_menu;
mod mini_player;
mod platform;
mod playback;
mod playlists;
mod queue;
mod queue_drag;
mod settings;
mod settings_page;
mod skin;
mod skin_doc;
mod skin_editor;
mod spotify;
mod strip_queue;
mod taskbar;
mod text_input;
mod theme;
mod themes;
mod tune;
mod updates;
mod whatsnew;
mod widgets;
mod windows;
mod zoom;

use std::path::PathBuf;

use gpui::{App, Application, Menu, MenuItem};

use crate::actions::*;
use crate::library::Library;
use crate::playback::Playback;
use crate::settings::{Settings, SettingsModel, StartWith};

/// `file:///Users/leo/Music/a%20b.flac` → `/Users/leo/Music/a b.flac`.
fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16);
    let mut out = Vec::with_capacity(rest.len());
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == b'%'
            && i + 2 < rest.len()
            && let (Some(high), Some(low)) = (hex(rest[i + 1]), hex(rest[i + 2]))
        {
            out.push((high * 16 + low) as u8);
            i += 3;
        } else {
            out.push(rest[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok().map(PathBuf::from)
}

fn main() {
    logfile::init();
    // Files and links passed on the command line (and by the system on Windows).
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if handoff::give(&args) {
        return;
    }
    let (links, files): (Vec<String>, Vec<String>) =
        args.into_iter().partition(|a| handoff::is_link(a));
    let (skins, files): (Vec<PathBuf>, Vec<PathBuf>) =
        files.into_iter().map(PathBuf::from).partition(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lumiskin"))
        });
    playback::queue_opened_paths(skins);
    handoff::open(links);

    let app = Application::new().with_assets(assets::Assets);
    // macOS "Open with LumiFi" and double-clicked files arrive as file:// URLs, possibly before
    // the window exists; playback picks them up on its next tick.
    app.on_open_urls(|urls| {
        let paths = urls.iter().filter_map(|u| file_url_to_path(u)).collect();
        playback::queue_opened_paths(paths);
        handoff::open(urls.into_iter().filter(|u| handoff::is_link(u)).collect());
    });
    app.run(move |cx: &mut App| {
        theme::install_fonts(cx);
        let mut settings = Settings::load();
        i18n::apply(&settings.language);
        widgets::set_plain(settings.performance);
        // The square mini player is now a skin that comes with LumiFi: whoever used it keeps it.
        skin::install_bundled();
        if settings.mini_style == settings::MiniStyle::Square
            && settings.skin.is_empty()
            && settings.skin_folder.is_none()
        {
            settings.skin = skin::SQUARE.into();
            settings.mini_style = settings::MiniStyle::Strip;
            settings.save();
        }
        let start_with_mini = settings.start_with == StartWith::Mini;
        let resume = settings.resume;
        let volume = settings.volume;
        let folders = settings.folders.clone();
        let (beta, check_updates) = (settings.beta, settings.check_updates);
        let settings_model = SettingsModel::install(settings, cx);
        let playback = Playback::install(volume, cx);
        // The equalizer and ReplayGain follow the settings while the music plays.
        let audio = playback.clone();
        cx.observe(&settings_model, move |settings, cx| {
            let before = i18n::current();
            let value = &settings.read(cx).value;
            i18n::apply(&value.language);
            widgets::set_plain(value.performance);
            // Spotify names the Home's rows in the language it is asked in.
            if i18n::current() != before {
                spotify::spotify(cx).update(cx, |s, cx| s.sync(cx));
            }
            audio.update(cx, |p, cx| p.settings_changed(cx));
        })
        .detach();
        // The play/pause button on the taskbar preview follows the music.
        cx.observe(&playback, |audio, cx| {
            taskbar::set_playing(!audio.read(cx).shown_paused());
        })
        .detach();
        // F7 / F8 / F9 on the Mac, and "Now Playing" in Control Centre.
        media_keys::install(cx);
        Library::install(folders, cx);
        playlists::Playlists::install(cx);
        lyrics::LyricsModel::install(cx);
        skin::install_active(cx);
        spotify::Spotify::install(cx);
        jam::install(cx);
        handoff::install(cx);
        updates::Updates::install(check_updates, beta, cx);

        actions::bind_keys(cx);
        text_input::bind_keys(cx);
        actions::register_global(cx);
        // Deferred: these actions arrive while a window is being updated, and windows can only
        // be opened, read and closed once that update is over.
        cx.on_action(|_: &ToggleLibrary, cx| cx.defer(windows::toggle_library));
        cx.on_action(|_: &OpenSettings, cx| cx.defer(|cx| windows::open_settings(None, cx)));
        cx.on_action(|_: &FocusSearch, cx| cx.defer(windows::focus_search));
        cx.on_app_quit(|_| {
            spotify::soloist::stop();
            async {}
        })
        .detach();
        // Closing the player (the library's close button) quits, like any music app; the
        // settings window alone does not keep LumiFi open.
        cx.on_window_closed(|cx| {
            // Checked once the current step is over: switching between library and mini player
            // closes one window before or after opening the other, and must not quit.
            cx.defer(|cx| {
                if !windows::player_is_open(cx) {
                    playback::playback(cx).update(cx, |p, _| p.save_session());
                    updates::before_quit(cx);
                    cx.quit();
                }
            });
        })
        .detach();
        cx.set_menus(vec![
            Menu {
                name: crate::i18n::t("LumiFi").into(),
                items: vec![
                    MenuItem::action(crate::i18n::t("Impostazioni…"), OpenSettings),
                    MenuItem::separator(),
                    MenuItem::action(crate::i18n::t("Esci da LumiFi"), Quit),
                ],
            },
            Menu {
                name: crate::i18n::t("File").into(),
                items: vec![MenuItem::action(crate::i18n::t("Apri…"), Open)],
            },
            Menu {
                name: crate::i18n::t("Riproduzione").into(),
                items: vec![
                    MenuItem::action(crate::i18n::t("Riproduci / Pausa"), TogglePlay),
                    MenuItem::action(crate::i18n::t("Successivo"), Next),
                    MenuItem::action(crate::i18n::t("Precedente"), Previous),
                    MenuItem::separator(),
                    MenuItem::action(crate::i18n::t("Avanti di 10 secondi"), SeekForward),
                    MenuItem::action(crate::i18n::t("Indietro di 10 secondi"), SeekBack),
                    MenuItem::separator(),
                    MenuItem::action(crate::i18n::t("Casuale"), ToggleShuffle),
                    MenuItem::action(crate::i18n::t("Ripeti"), CycleRepeat),
                    MenuItem::separator(),
                    MenuItem::action(crate::i18n::t("Alza il volume"), VolumeUp),
                    MenuItem::action(crate::i18n::t("Abbassa il volume"), VolumeDown),
                    MenuItem::action(crate::i18n::t("Silenzia"), ToggleMute),
                ],
            },
            Menu {
                name: crate::i18n::t("Vista").into(),
                items: vec![
                    MenuItem::action(crate::i18n::t("Libreria / Mini player"), ToggleLibrary),
                    MenuItem::action(crate::i18n::t("Cerca"), FocusSearch),
                    MenuItem::action(crate::i18n::t("Sempre in primo piano"), ToggleOnTop),
                ],
            },
        ]);

        if start_with_mini {
            windows::open_mini(cx);
        } else {
            windows::open_library(cx);
        }
        if !files.is_empty() {
            playback.update(cx, |p, cx| p.open_paths(files.clone(), cx));
        } else if resume {
            playback.update(cx, |p, cx| p.resume_session(cx));
        }
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::file_url_to_path;
    use std::path::PathBuf;

    #[test]
    fn decodes_file_urls() {
        assert_eq!(
            file_url_to_path("file:///Users/leo/Music/a%20b.flac"),
            Some(PathBuf::from("/Users/leo/Music/a b.flac"))
        );
        assert_eq!(
            file_url_to_path("file:///x/caff%C3%A8.mp3"),
            Some(PathBuf::from("/x/caffè.mp3"))
        );
        assert_eq!(file_url_to_path("https://example.com"), None);
    }
}
