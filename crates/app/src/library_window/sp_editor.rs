//! Creating and changing Spotify playlists from LumiFi: the details window (name, description,
//! cover, public or private), deleting, saving someone else's playlist, and putting tracks in,
//! taking them out and moving them.

use std::path::PathBuf;

use crate::zoom::px;
use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, PathPromptOptions, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::*,
};

use super::{LibraryWindow, Page};
use crate::spotify::playlists::{self, Details};
use crate::spotify::{catalog, spotify, track_id};
use crate::text_input::{InputEvent, TextInput};
use crate::theme::Theme;
use crate::widgets::icon;

/// The details window, while it is open.
pub(super) struct SpEditor {
    /// `None`: a new playlist.
    id: Option<String>,
    name: Entity<TextInput>,
    description: Entity<TextInput>,
    /// A new cover picked from the computer.
    cover: Option<PathBuf>,
    public: bool,
    /// Tracks to put in the new playlist.
    tracks: Vec<String>,
    saving: bool,
}

impl LibraryWindow {
    /// Opens the details window for a playlist (`None`: a new one).
    pub(super) fn open_sp_editor(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_sp_editor_with(id, Vec::new(), window, cx);
    }

    pub(super) fn open_sp_editor_with(
        &mut self,
        id: Option<String>,
        tracks: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = id
            .as_deref()
            .and_then(|id| catalog().read().ok()?.playlist(id).cloned());
        let (name, description, public) = match &current {
            Some(p) => (p.name.clone(), p.description.clone(), p.public),
            None => (
                crate::i18n::t("Nuova playlist").to_owned(),
                String::new(),
                false,
            ),
        };
        let name = cx.new(|cx| {
            let mut input = TextInput::new(crate::i18n::t("Nome della playlist"), cx);
            input.set_text(name, cx);
            input.select_all_text(cx);
            input
        });
        let description = cx.new(|cx| {
            let mut input =
                TextInput::new(crate::i18n::t("Aggiungi una descrizione (facoltativa)"), cx);
            input.set_text(description, cx);
            input
        });
        for input in [&name, &description] {
            let subscription =
                cx.subscribe_in(input, window, |this, _, event, window, cx| match event {
                    InputEvent::Submit => this.save_sp_editor(window, cx),
                    InputEvent::Cancel => this.close_sp_editor(window, cx),
                    InputEvent::Changed => {}
                });
            self._subscriptions.push(subscription);
        }
        let focus = name.read(cx).focus_handle_ref().clone();
        window.focus(&focus);
        self.close_menu(cx);
        self.sp_editor = Some(SpEditor {
            id,
            name,
            description,
            cover: None,
            public,
            tracks,
            saving: false,
        });
        cx.notify();
    }

    fn close_sp_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sp_editor = None;
        window.focus(&self.body_focus);
        cx.notify();
    }

    fn pick_sp_cover(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::t("Usa come copertina").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = answer.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |this, cx| {
                    if let Some(editor) = this.sp_editor.as_mut() {
                        editor.cover = Some(path);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn save_sp_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.sp_editor.as_mut() else {
            return;
        };
        if editor.saving {
            return;
        }
        let name = editor.name.read(cx).text().trim().to_owned();
        let description = editor.description.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let cover = match &editor.cover {
            Some(path) => match std::fs::read(path) {
                Ok(bytes) => Some(bytes),
                Err(error) => {
                    spotify(cx).update(cx, |s, cx| {
                        s.notify_user(
                            crate::tr!(
                                "Non riesco ad aprire l'immagine: {error}",
                                "Can't open the image: {error}",
                                "Não foi possível abrir a imagem: {error}",
                                "Impossible d'ouvrir l'image : {error}",
                                "Das Bild lässt sich nicht öffnen: {error}",
                                "No se puede abrir la imagen: {error}"
                            ),
                            cx,
                        )
                    });
                    return;
                }
            },
            None => None,
        };
        let current = editor
            .id
            .as_deref()
            .and_then(|id| catalog().read().ok()?.playlist(id).cloned());
        // Only what changed.
        let details = Details {
            name: (current.as_ref().map(|p| p.name.as_str()) != Some(name.as_str()))
                .then(|| name.clone()),
            description: (current.as_ref().map(|p| p.description.as_str())
                != Some(description.as_str()))
            .then(|| description.clone())
            .filter(|d| current.is_some() || !d.is_empty()),
            cover,
            public: (current.as_ref().map(|p| p.public) != Some(editor.public))
                .then_some(editor.public)
                .filter(|p| current.is_some() || *p),
        };
        editor.saving = true;
        let id = editor.id.clone();
        let tracks = editor.tracks.clone();
        cx.notify();
        let job = cx.background_spawn(async move {
            match id {
                Some(id) => playlists::edit_details(&id, details).map(|()| id),
                None => {
                    let id = playlists::create(details)?;
                    playlists::add_tracks(&id, &tracks)?;
                    Ok(id)
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(id) => {
                    let created = this.sp_editor.as_ref().is_some_and(|e| e.id.is_none());
                    this.close_sp_editor(window, cx);
                    if created {
                        this.go(Page::SpPlaylist(id), cx);
                    }
                }
                Err(error) => {
                    log::warn!("spotify playlist: {error:#}");
                    if let Some(editor) = this.sp_editor.as_mut() {
                        editor.saving = false;
                    }
                    spotify(cx).update(cx, |s, cx| {
                        s.notify_user(
                            crate::tr!(
                                "Spotify non ha salvato la playlist: {error}",
                                "Spotify didn't save the playlist: {error}",
                                "O Spotify não salvou a playlist: {error}",
                                "Spotify n'a pas enregistré la playlist : {error}",
                                "Spotify hat die Playlist nicht gespeichert: {error}",
                                "Spotify no ha guardado la playlist: {error}"
                            ),
                            cx,
                        )
                    });
                }
            });
        })
        .detach();
    }

    /// Takes the playlist out of the library (deletes it if it is the user's).
    pub(super) fn delete_sp_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        if self.page == Page::SpPlaylist(id.clone()) {
            self.go(Page::SpPlaylists, cx);
        }
        self.settings.update(cx, |s, cx| {
            s.update(cx, |v| v.spotify_pins.retain(|p| p != &id))
        });
        spotify(cx).update(cx, |s, cx| {
            s.change(
                crate::i18n::t("Eliminazione della playlist"),
                move || playlists::delete(&id),
                cx,
            )
        });
    }

    pub(super) fn follow_sp_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        spotify(cx).update(cx, |s, cx| {
            s.change(
                crate::i18n::t("Salvataggio della playlist"),
                move || playlists::follow(&id),
                cx,
            )
        });
    }

    /// Puts tracks in a Spotify playlist. Files from the computer cannot go there: it says so.
    pub(super) fn add_to_spotify_playlist(
        &mut self,
        id: &str,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let tracks: Vec<String> = paths
            .iter()
            .filter_map(|p| track_id(p).map(str::to_owned))
            .collect();
        let local = paths.len() - tracks.len();
        let spotify = spotify(cx);
        if local > 0 {
            spotify.update(cx, |s, cx| {
                s.notify_user(
                    if tracks.is_empty() {
                        crate::i18n::t("I file del computer non si possono mettere nelle playlist di Spotify.")
                            .into()
                    } else {
                        format!(
                            "{local} file del computer non si possono mettere nelle playlist di Spotify: aggiungo solo i brani di Spotify."
                        )
                    },
                    cx,
                )
            });
        }
        if tracks.is_empty() {
            return;
        }
        let editable = catalog()
            .read()
            .ok()
            .and_then(|c| c.playlist(id).map(|p| p.editable))
            .unwrap_or(false);
        if !editable {
            spotify.update(cx, |s, cx| {
                s.notify_user(
                    crate::i18n::t("Questa playlist non è tua: Spotify non permette di cambiarla.")
                        .into(),
                    cx,
                )
            });
            return;
        }
        let id = id.to_owned();
        // Remembered for the menu's "Add to playlist", most used first.
        crate::settings::settings(cx).update(cx, |model, cx| {
            model.update(cx, |s| *s.playlist_use.entry(id.clone()).or_default() += 1)
        });
        spotify.update(cx, |s, cx| {
            s.change(
                crate::i18n::t("Aggiunta alla playlist"),
                move || playlists::add_tracks(&id, &tracks),
                cx,
            )
        });
    }

    pub(super) fn remove_from_spotify_playlist(
        &mut self,
        id: &str,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let tracks: Vec<String> = paths
            .iter()
            .filter_map(|p| track_id(p).map(str::to_owned))
            .collect();
        let id = id.to_owned();
        // Off the screen at once; Spotify follows.
        catalog::update(|c| {
            if let Some(p) = c.playlist_mut(&id) {
                p.tracks.retain(|t| !tracks.contains(t));
                p.total = p.tracks.len();
            }
        });
        spotify(cx).update(cx, |s, cx| {
            s.change(
                crate::i18n::t("Rimozione dalla playlist"),
                move || {
                    let result = playlists::remove_tracks(&id, &tracks);
                    if result.is_err() {
                        // Show it as Spotify has it.
                        catalog::update(|c| {
                            if let Some(p) = c.playlist_mut(&id) {
                                p.snapshot.clear();
                                p.loaded = false;
                            }
                        });
                    }
                    result
                },
                cx,
            )
        });
    }

    pub(super) fn move_in_spotify_playlist(
        &mut self,
        id: &str,
        from: usize,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        let id = id.to_owned();
        spotify(cx).update(cx, |s, cx| {
            s.change(
                crate::i18n::t("Spostamento nella playlist"),
                move || playlists::move_track(&id, from, to),
                cx,
            )
        });
    }

    pub(super) fn render_sp_editor(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.sp_editor.as_ref()?;
        let existing = editor
            .id
            .as_deref()
            .and_then(|id| catalog().read().ok()?.playlist(id).cloned());
        let cover: Option<PathBuf> = editor.cover.clone().or_else(|| {
            existing
                .as_ref()
                .and_then(|p| p.image.as_deref())
                .and_then(crate::spotify::covers::cover_path)
        });
        let title: SharedString = if editor.id.is_some() {
            crate::i18n::t("Modifica dettagli").into()
        } else {
            crate::i18n::t("Nuova playlist su Spotify").into()
        };
        let field = |label: &'static str, input: Entity<TextInput>| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.faint)
                        .child(label),
                )
                .child(
                    div()
                        .h(px(36.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .bg(theme.field)
                        .border_1()
                        .border_color(theme.hairline_strong)
                        .child(input),
                )
        };
        let public = editor.public;
        let saving = editor.saving;
        Some(
            super::overlays::modal_backdrop(theme)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        if !this.sp_editor.as_ref().is_some_and(|e| e.saving) {
                            this.close_sp_editor(window, cx)
                        }
                    }),
                )
                .child(
                    div()
                        .id("sp-editor")
                        .occlude()
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .w(px(520.))
                        .px(px(26.))
                        .pt(px(24.))
                        .pb(px(22.))
                        .rounded(px(16.))
                        .bg(theme.raised)
                        .border_1()
                        .border_color(theme.hairline_strong)
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(18.))
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(18.))
                                .child(
                                    div()
                                        .id("sp-editor-cover")
                                        .size(px(150.))
                                        .flex_none()
                                        .rounded(px(10.))
                                        .overflow_hidden()
                                        .bg(theme.hover)
                                        .cursor_pointer()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(6.))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.pick_sp_cover(cx)),
                                        )
                                        .map(|d| match cover {
                                            Some(path) => d.child(
                                                img(path)
                                                    .size_full()
                                                    .rounded(px(10.))
                                                    .object_fit(ObjectFit::Cover),
                                            ),
                                            None => d.child(icon("edit", 26., theme.faint)).child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(theme.faint)
                                                    .child(crate::i18n::t("Scegli una copertina")),
                                            ),
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(12.))
                                        .child(field("NOME", editor.name.clone()))
                                        .child(field("DESCRIZIONE", editor.description.clone()))
                                        .child(
                                            div()
                                                .id("sp-editor-public")
                                                .flex()
                                                .items_center()
                                                .gap(px(10.))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if let Some(e) = this.sp_editor.as_mut() {
                                                        e.public = !e.public;
                                                        cx.notify();
                                                    }
                                                }))
                                                .child(crate::widgets::switch(public, theme))
                                                .child(div().text_size(px(13.)).child(if public {
                                                    crate::i18n::t(
                                                        "Pubblica: compare nel tuo profilo",
                                                    )
                                                } else {
                                                    crate::i18n::t("Privata: la vedi solo tu")
                                                })),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(10.))
                                .child(
                                    super::overlays::button(
                                        "sp-editor-cancel",
                                        crate::i18n::t("Annulla"),
                                        false,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.close_sp_editor(window, cx),
                                    )),
                                )
                                .child(
                                    super::overlays::button(
                                        "sp-editor-save",
                                        if saving {
                                            crate::i18n::t("Salvataggio…")
                                        } else {
                                            crate::i18n::t("Salva")
                                        },
                                        true,
                                        theme,
                                    )
                                    .when(saving, |d| d.opacity(0.6))
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.save_sp_editor(window, cx),
                                    )),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The message about the last Spotify change that did not work.
    pub(super) fn render_sp_notice(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (text, guide) = {
            let s = spotify(cx).read(cx);
            (s.notice.clone()?, s.notice_guide)
        };
        Some(
            div()
                .absolute()
                .bottom(px(108.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("sp-notice")
                        .occlude()
                        .max_w(px(560.))
                        .px(px(16.))
                        .py(px(10.))
                        .rounded(px(10.))
                        .bg(theme.raised)
                        .border_1()
                        .border_color(theme.hairline_strong)
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .cursor_pointer()
                        .on_click(|_, _, cx| {
                            spotify(cx).update(cx, |s, cx| {
                                s.notice = None;
                                cx.notify();
                            })
                        })
                        .child(icon("info", 16., theme.accent))
                        .child(div().flex_1().min_w_0().text_size(px(13.)).child(text))
                        .when(guide, |d| {
                            d.child(
                                super::overlays::button(
                                    "sp-notice-guide",
                                    crate::i18n::t("Risolvi"),
                                    true,
                                    theme,
                                )
                                .h(px(32.))
                                .flex_none()
                                .on_click(|_, _, cx| {
                                    cx.stop_propagation();
                                    spotify(cx).update(cx, |s, cx| s.open_guide(cx))
                                }),
                            )
                        })
                        .child(icon("close", 12., theme.faint)),
                )
                .into_any_element(),
        )
    }
}
