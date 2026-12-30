//! What opens over the library: the right-click menu, the new-version window and the welcome.

use crate::zoom::px;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, PathPromptOptions, SharedString, StatefulInteractiveElement, Styled, anchored,
    deferred, div, prelude::*,
};

use super::LibraryWindow;
use super::parts::thousands;
use crate::settings::Settings;
use crate::theme::{Theme, ThemeMode};
use crate::updates::{CURRENT, Install, label};
use crate::widgets::OneLine as _;
use crate::widgets::{icon, logo};

const WELCOME_STEPS: usize = 6;

impl LibraryWindow {
    pub(super) fn render_overlays(
        &mut self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut layers = Vec::new();
        if let Some(menu) = self.render_menu(theme, cx) {
            layers.push(menu);
        }
        if let Some(release) = self.whats_new.clone() {
            layers.push(self.render_whats_new(release, theme, cx));
        }
        if self.updates.read(cx).dialog_open {
            layers.push(self.render_update_dialog(theme, cx));
        }
        if let Some(notice) = self.render_sp_notice(theme, cx) {
            layers.push(notice);
        }
        if let Some(editor) = self.render_sp_editor(theme, cx) {
            layers.push(editor);
        }
        if let Some(step) = self.welcome {
            layers.push(self.render_welcome(step, theme, cx));
        }
        if let Some(step) = self.spotify.read(cx).guide {
            layers.push(self.render_guide(step, theme, cx));
        }
        layers
    }

    fn render_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let items = menu
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let action = item.action.clone();
                let color = if item.danger {
                    gpui::rgb(0xe5484d)
                } else {
                    theme.text
                };
                div()
                    .when(item.separated && i > 0, |d| {
                        d.mt(px(4.))
                            .pt(px(4.))
                            .border_t_1()
                            .border_color(theme.hairline)
                    })
                    .child(
                        div()
                            .id(("menu-item", i))
                            .h(px(32.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .rounded(px(6.))
                            .text_color(color)
                            .cursor_pointer()
                            .hover(|d| d.bg(theme.hover))
                            .child(match item.icon {
                                Some(name) => icon(name, 14., color).into_any_element(),
                                None => div().w(px(14.)).into_any_element(),
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .one_line()
                                    .child(item.label.clone()),
                            )
                            .when(item.opens_pick, |d| {
                                d.bg(if menu.pick_open {
                                    theme.hover
                                } else {
                                    gpui::transparent_black().into()
                                })
                                .child(icon(
                                    "chevron-right",
                                    12.,
                                    theme.muted,
                                ))
                            })
                            // Over this row the list of playlists opens; over the others it
                            // closes.
                            .on_hover({
                                let opens = item.opens_pick;
                                cx.listener(move |this, hovered: &bool, window, cx| {
                                    if !*hovered {
                                        return;
                                    }
                                    if opens {
                                        this.open_pick(window, cx);
                                    } else {
                                        this.close_pick(cx);
                                    }
                                })
                            })
                            .on_click({
                                let opens = item.opens_pick;
                                cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    if opens {
                                        this.open_pick(window, cx);
                                        return;
                                    }
                                    this.menu = None;
                                    action(this, window, cx);
                                    cx.notify();
                                })
                            }),
                    )
                    .when(item.opens_pick && menu.pick_open, |d| {
                        d.relative().child(self.render_pick(menu, theme, cx))
                    })
            })
            .collect::<Vec<_>>();
        let position = menu.position;
        Some(
            div()
                .id("menu-layer")
                .absolute()
                .inset_0()
                // A click anywhere else closes the menu.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.close_menu(cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| this.close_menu(cx)),
                )
                .child(deferred(
                    anchored()
                        .position(position)
                        .snap_to_window_with_margin(gpui::px(8.))
                        .child(
                            div()
                                .id("menu")
                                .occlude()
                                .min_w(px(220.))
                                .max_w(px(320.))
                                .p(px(4.))
                                .rounded(px(10.))
                                .bg(theme.raised)
                                .border_1()
                                .border_color(theme.hairline_strong)
                                .shadow_lg()
                                .text_size(px(13.))
                                .children(items),
                        ),
                ))
                .into_any_element(),
        )
    }

    /// The list of playlists beside the menu: a search field, "New playlist" and every playlist
    /// the songs can go in, scrolling.
    fn render_pick(
        &self,
        menu: &super::parts::Menu,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((paths, shown_in)) = menu.pick.clone() else {
            return div().into_any_element();
        };
        let leave_out = shown_in
            .as_deref()
            .and_then(|l| l.strip_prefix("spotify:playlist:"))
            .map(str::to_owned);
        let lists = self.pick_lists(leave_out.as_deref(), cx);
        const WIDTH: f32 = 280.;
        // Beside the menu on the right, or on the left where the window ends.
        let (window_width, _, zoom) = self.window_now;
        let rem = zoom;
        let on_left = f32::from(menu.position.x) + (320. + WIDTH + 24.) * rem > window_width;
        let tracks: Vec<String> = paths
            .iter()
            .filter_map(|p| crate::spotify::track_id(p).map(str::to_owned))
            .collect();
        let row = |id: SharedString| {
            div()
                .id(id)
                .h(px(40.))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|d| d.bg(theme.hover))
        };
        let new_list = row("pick-new".into())
            .child(
                div()
                    .size(px(28.))
                    .flex_none()
                    .rounded(px(5.))
                    .bg(theme.hover)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("plus", 14., theme.text)),
            )
            .child(crate::i18n::t("Nuova playlist"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.menu = None;
                this.open_sp_editor_with(None, tracks.clone(), window, cx);
                cx.notify();
            }));
        let rows: Vec<AnyElement> = lists
            .into_iter()
            .map(|(id, name, image)| {
                let paths = paths.clone();
                row(format!("pick-{id}").into())
                    .child(div().size(px(28.)).flex_none().child(super::parts::cover(
                        super::spotify_pages::cover_of(image.as_deref()).as_deref(),
                        Some(28.),
                        5.,
                        theme,
                    )))
                    .child(div().flex_1().min_w_0().one_line().child(name))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.menu = None;
                        this.add_to_spotify_playlist(&id, paths.clone(), cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty();
        let panel = div()
            .id("pick")
            .occlude()
            .w(px(WIDTH))
            .p(px(4.))
            .flex()
            .flex_col()
            .rounded(px(10.))
            .bg(theme.raised)
            .border_1()
            .border_color(theme.hairline_strong)
            .shadow_lg()
            .text_size(px(13.))
            .text_color(theme.text)
            .child(
                div()
                    .m(px(4.))
                    .h(px(32.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(16.))
                    .bg(theme.hover)
                    .child(icon("search", 13., theme.muted))
                    .child(div().flex_1().min_w_0().child(self.pick_filter.clone())),
            )
            .child(new_list)
            .child(div().my(px(4.)).h(px(1.)).bg(theme.hairline))
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id("pick-list")
                            .max_h(px(320.))
                            .overflow_y_scroll()
                            .track_scroll(&self.pick_scroll)
                            .flex()
                            .flex_col()
                            .children(rows)
                            .when(empty, |d| {
                                d.child(
                                    div()
                                        .px(px(10.))
                                        .py(px(10.))
                                        .text_color(theme.muted)
                                        .child(crate::i18n::t("Nessuna playlist trovata.")),
                                )
                            }),
                    )
                    // The wheel scrolls this list, not the page under it.
                    .child(super::autoscroll::own_wheel()),
            );
        div()
            .absolute()
            .top(px(-4.))
            .map(|d| {
                if on_left {
                    d.right_full().mr(px(6.))
                } else {
                    d.left_full().ml(px(6.))
                }
            })
            .child(
                anchored()
                    .anchor(if on_left {
                        gpui::Corner::TopRight
                    } else {
                        gpui::Corner::TopLeft
                    })
                    .snap_to_window_with_margin(gpui::px(8.))
                    .child(panel),
            )
            .into_any_element()
    }

    fn render_update_dialog(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let release = self.updates.read(cx).available().cloned();
        let Some(release) = release else {
            return div().into_any_element();
        };
        let url = release.url.clone();
        let (can_install, install) = {
            let u = self.updates.read(cx);
            (u.can_install(), u.install.clone())
        };
        let footer: SharedString = if !can_install && cfg!(target_os = "macos") {
            crate::i18n::t("Questa copia di LumiFi non si aggiorna da sola: scaricala da GitHub e trascinala in Applicazioni, da lì in poi si aggiorna da sola.")
                .into()
        } else if !can_install {
            crate::i18n::t("Questa copia di LumiFi non è installata: scarica l'installer da GitHub, da lì in poi si aggiorna da sola.")
                .into()
        } else {
            match &install {
                Install::Downloading(Some(f)) => crate::tr!(
                    "Download in corso… {}%",
                    "Downloading… {}%",
                    "Baixando… {}%",
                    "Téléchargement… {}%",
                    "Wird heruntergeladen … {}%",
                    "Descargando… {}%",
                    (f * 100.0).round() as u32
                )
                .into(),
                Install::Downloading(None) => crate::i18n::t("Download in corso…").into(),
                Install::Ready(_) => {
                    crate::i18n::t("Scaricato. Riavvia LumiFi per completare.").into()
                }
                Install::Installing => crate::i18n::t("Installazione in corso…").into(),
                Install::Failed(reason) => crate::tr!(
                    "L'aggiornamento non è stato installato: {reason}",
                    "The update wasn't installed: {reason}",
                    "A atualização não foi instalada: {reason}",
                    "La mise à jour n'a pas été installée : {reason}",
                    "Das Update wurde nicht installiert: {reason}",
                    "La actualización no se ha instalado: {reason}"
                )
                .into(),
                Install::None => crate::i18n::t(
                    "Si installa in pochi secondi; quello che stai ascoltando riparte da dove era.",
                )
                .into(),
            }
        };
        let busy = matches!(install, Install::Downloading(_) | Install::Installing);
        let main_label: &'static str = if !can_install {
            crate::i18n::t("Scarica l'installer")
        } else if matches!(install, Install::Failed(_)) {
            crate::i18n::t("Riprova")
        } else if matches!(install, Install::Ready(_)) {
            crate::i18n::t("Riavvia per aggiornare")
        } else {
            crate::i18n::t("Aggiorna e riavvia")
        };
        modal_backdrop(theme)
            .child(
                div()
                    .id("update-dialog")
                    .occlude()
                    .w(px(460.))
                    .px(px(28.))
                    .pt(px(26.))
                    .pb(px(22.))
                    .rounded(px(16.))
                    .bg(theme.raised)
                    .border_1()
                    .border_color(theme.hairline_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(logo(48., theme))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(crate::tr!(
                                                "È disponibile LumiFi {}",
                                                "LumiFi {} is available",
                                                "LumiFi {} está disponível",
                                                "LumiFi {} est disponible",
                                                "LumiFi {} ist verfügbar",
                                                "LumiFi {} está disponible",
                                                label(&release.version)
                                            )),
                                    )
                                    .child(
                                        div().text_size(px(12.5)).text_color(theme.muted).child(
                                            crate::tr!(
                                                "Tu hai la {}",
                                                "You have {}",
                                                "Você tem a {}",
                                                "Vous avez la {}",
                                                "Du hast {}",
                                                "Tú tienes la {}",
                                                label(CURRENT)
                                            ),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .px(px(14.))
                            .py(px(12.))
                            .rounded(px(10.))
                            .bg(theme.field)
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .child(crate::i18n::t("NOVITÀ")),
                            )
                            .children(release.notes.iter().map(|note| {
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .line_height(px(19.))
                                    .child("•")
                                    // min_w_0: lets a long note wrap inside the box.
                                    .child(div().flex_1().min_w_0().child(note.clone()))
                            }))
                            .child(
                                div()
                                    .id("all-notes")
                                    .text_size(px(12.5))
                                    .text_color(theme.accent_text)
                                    .cursor_pointer()
                                    .child(crate::i18n::t("Tutte le note su GitHub"))
                                    .on_click({
                                        let url = url.clone();
                                        move |_, _, cx| cx.open_url(&url)
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .child(footer),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(
                                button("update-later", crate::i18n::t("Più tardi"), false, theme)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.updates.update(cx, |u, cx| u.set_dialog(false, cx))
                                    })),
                            )
                            .child(
                                button("update-download", main_label, true, theme)
                                    .when(busy, |b| b.opacity(0.5))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        if busy {
                                            return;
                                        }
                                        if can_install {
                                            this.updates
                                                .update(cx, |u, cx| u.install_and_restart(cx));
                                        } else {
                                            cx.open_url(&url);
                                            this.updates.update(cx, |u, cx| u.set_dialog(false, cx))
                                        }
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// "Novità": the notes of this version, as LumiPDF shows them after an update.
    fn render_whats_new(
        &self,
        release: crate::whatsnew::Release,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tag_colors = |tag: &str| match tag {
            "new" => (theme.accent_soft, theme.accent_text),
            "better" => (
                gpui::rgba(if theme.dark { 0x16a4e238 } else { 0x16a4e21c }),
                gpui::rgb(if theme.dark { 0x5abdf2 } else { 0x007eb0 }),
            ),
            _ => (
                gpui::rgba(if theme.dark { 0x1cb65738 } else { 0x1cb6571c }),
                gpui::rgb(if theme.dark { 0x76c788 } else { 0x00893d }),
            ),
        };
        modal_backdrop(theme)
            .child(
                div()
                    .id("whats-new")
                    .occlude()
                    .w(px(520.))
                    .max_h(px(620.))
                    .rounded(px(16.))
                    .bg(theme.raised)
                    .border_1()
                    .border_color(theme.hairline_strong)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(28.))
                            .pt(px(26.))
                            .pb(px(14.))
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(logo(44., theme))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .font_family(crate::theme::title_font())
                                            .text_size(px(20.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(crate::tr!(
                                                "Novità di {}",
                                                "What's new in {}",
                                                "Novidades de {}",
                                                "Nouveautés de {}",
                                                "Neu in {}",
                                                "Novedades de {}",
                                                release.title
                                            )),
                                    )
                                    .child(
                                        div().text_size(px(12.5)).text_color(theme.muted).child(
                                            crate::tr!(
                                                "Versione {}",
                                                "Version {}",
                                                "Versão {}",
                                                "Version {}",
                                                "Version {}",
                                                "Versión {}",
                                                crate::updates::label(&release.version)
                                            ),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("whats-new-items")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(28.))
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .children(release.items.iter().map(|item| {
                                let (bg, fg) = tag_colors(&item.tag);
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(
                                                div()
                                                    .px(px(7.))
                                                    .py(px(1.))
                                                    .rounded(px(6.))
                                                    .bg(bg)
                                                    .text_color(fg)
                                                    .text_size(px(11.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(crate::whatsnew::tag_label(&item.tag)),
                                            )
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(item.title.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme.muted)
                                            .line_height(px(19.))
                                            .child(item.text.clone()),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .px(px(28.))
                            .pt(px(16.))
                            .pb(px(22.))
                            .flex()
                            .justify_end()
                            .child(
                                button("whats-new-ok", crate::i18n::t("Continua"), true, theme)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.whats_new = None;
                                        this.settings.update(cx, |s, cx| {
                                            s.update(cx, |v| {
                                                v.seen_version =
                                                    env!("CARGO_PKG_VERSION").to_owned()
                                            })
                                        });
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn add_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some(crate::i18n::t("Aggiungi").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await {
                let _ = this.update(cx, |this, cx| {
                    this.settings.update(cx, |s, cx| {
                        s.update(cx, |v| {
                            for path in paths {
                                if !v.folders.contains(&path) {
                                    v.folders.push(path);
                                }
                            }
                        })
                    });
                    let folders = this.settings.read(cx).value.folders.clone();
                    this.library.update(cx, |l, cx| l.rescan(folders, cx));
                });
            }
        })
        .detach();
    }

    fn render_welcome(&mut self, step: usize, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let value: Settings = self.settings.read(cx).value.clone();
        let dots = (0..WELCOME_STEPS).map(|i| {
            div()
                .w(px(if i == step { 20. } else { 6. }))
                .h(px(6.))
                .rounded(px(3.))
                .bg(if i == step {
                    theme.accent
                } else {
                    theme.switch_off
                })
        });
        let body: AnyElement = match step {
            0 => div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(14.))
                .child(logo(84., theme))
                .child(
                    div()
                        .text_size(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .child(crate::i18n::t("Benvenuto in LumiFi")),
                )
                .child(
                    div()
                        .max_w(px(380.))
                        .text_center()
                        .text_size(px(14.))
                        .line_height(px(21.))
                        .text_color(theme.muted)
                        .child(crate::i18n::t("Spotify e la musica sul tuo computer, in un player piccolo e leggero. Poche scelte veloci e si parte; puoi cambiarle tutte dopo.")),
                )
                .child(
                    crate::widgets::languages(
                        &value.language,
                        theme,
                        cx.listener(|this, code: &&'static str, _, cx| {
                            let code = *code;
                            this.settings
                                .update(cx, |s, cx| s.update(cx, |v| v.language = code.to_owned()))
                        }),
                    )
                    .justify_center()
                    .max_w(px(420.))
                    .mt(px(8.)),
                )
                .into_any_element(),
            1 => {
                let card = |id: &'static str, label: &'static str, mode: ThemeMode, left: gpui::Rgba, right: gpui::Rgba, bar: gpui::Rgba, cx: &mut Context<Self>| {
                    let on = value.theme == mode;
                    div()
                        .id(id)
                        .flex_1()
                        .p(px(10.))
                        .rounded(px(12.))
                        .border(px(if on { 2. } else { 1. }))
                        .border_color(if on { theme.accent } else { theme.hairline })
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .h(px(74.))
                                .rounded(px(8.))
                                .overflow_hidden()
                                .border_1()
                                .border_color(theme.hairline)
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .child(div().flex_1().bg(left))
                                        .child(div().flex_1().bg(right)),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(8.))
                                        .right(px(8.))
                                        .bottom(px(8.))
                                        .h(px(14.))
                                        .rounded(px(4.))
                                        .bg(bar)
                                        .flex()
                                        .items_center()
                                        .pl(px(4.))
                                        .child(div().size(px(8.)).rounded_full().bg(theme.accent)),
                                ),
                        )
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.settings.update(cx, |s, cx| s.update(cx, |v| v.theme = mode))
                        }))
                };
                let dark = gpui::rgb(0x0d0d0e);
                let light = gpui::rgb(0xf7f6f4);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(h1(crate::i18n::t("Chiaro o scuro?")))
                    .child(p(crate::i18n::t("L'aspetto di LumiFi, nel mini player e nell'app."), theme))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .child(card("w-dark", crate::i18n::t("Scuro"), ThemeMode::Dark, dark, dark, gpui::rgb(0x18181a), cx))
                            .child(card("w-light", crate::i18n::t("Chiaro"), ThemeMode::Light, light, light, gpui::rgb(0xffffff), cx))
                            .child(card("w-system", crate::i18n::t("Come il sistema"), ThemeMode::System, dark, light, gpui::rgb(0x8b8b90), cx)),
                    )
                    .into_any_element()
            }
            2 => self.welcome_spotify(theme, cx),
            3 => {
                let data = self.library.read(cx).data();
                let scanning = self.library.read(cx).scan_progress();
                let found = match scanning {
                    Some((_, found)) if found > 0 => crate::tr!("{} brani trovati finora", "{} songs found so far", "{} músicas encontradas até agora", "{} titres trouvés jusqu'ici", "{} Songs bisher gefunden", "{} canciones encontradas hasta ahora", thousands(found)),
                    Some(_) => crate::i18n::t("Sto cercando…").to_owned(),
                    None => crate::tr!("{} brani trovati", "{} songs found", "{} músicas encontradas", "{} titres trouvés", "{} Songs gefunden", "{} canciones encontradas", thousands(data.tracks.len())),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(h1(crate::i18n::t("Dov'è la tua musica?")))
                    .child(p(crate::i18n::t("LumiFi legge le cartelle che scegli. Vanno bene anche dischi esterni e NAS."), theme))
                    .child(
                        div()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(theme.hairline)
                            .overflow_hidden()
                            .children(value.folders.iter().map(|folder| {
                                let name = folder
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| folder.display().to_string());
                                div()
                                    .px(px(14.))
                                    .py(px(12.))
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .border_b_1()
                                    .border_color(theme.hairline)
                                    .child(icon("folder", 18., theme.accent_text))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(theme.muted)
                                                    .one_line()
                                                    .child(folder.display().to_string()),
                                            ),
                                    )
                                    .child(icon("check", 16., theme.accent_text))
                            }))
                            .child(
                                div()
                                    .id("w-add-folder")
                                    .min_h(px(44.))
                                    .px(px(14.))
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .cursor_pointer()
                                    .hover(|d| d.bg(theme.hover))
                                    .child(icon("plus", 16., theme.muted))
                                    .child(if value.folders.is_empty() {
                                        crate::i18n::t("Scegli una cartella")
                                    } else {
                                        crate::i18n::t("Aggiungi un'altra cartella")
                                    })
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_folder(cx))),
                            ),
                    )
                    .child(div().text_size(px(12.)).text_color(theme.muted).child(found))
                    .into_any_element()
            }
            4 => self.welcome_updates(&value, theme, cx),
            _ => self.welcome_tips(theme),
        };
        let next_label: SharedString = match step {
            0 => crate::i18n::t("Iniziamo").into(),
            s if s + 1 == WELCOME_STEPS => crate::i18n::t("Inizia ad ascoltare").into(),
            _ => crate::i18n::t("Avanti").into(),
        };
        modal_backdrop(theme)
            .child(
                div()
                    .id("welcome")
                    .occlude()
                    .w(px(560.))
                    .max_h(gpui::relative(0.96))
                    // Fixed, so the buttons stay where they are from one step to the next.
                    .h(px(560.))
                    .px(px(32.))
                    .pt(px(28.))
                    .pb(px(24.))
                    .rounded(px(16.))
                    .bg(theme.raised)
                    .border_1()
                    .border_color(theme.hairline)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_center()
                            .gap(px(6.))
                            .children(dots),
                    )
                    .child(
                        div()
                            .id(("w-body", step))
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_between()
                            .child(if step > 0 {
                                div()
                                    .id("w-back")
                                    .h(px(36.))
                                    .px(px(14.))
                                    .flex()
                                    .items_center()
                                    .rounded(px(8.))
                                    .text_color(theme.muted)
                                    .cursor_pointer()
                                    .hover(|d| d.bg(theme.hover))
                                    .child(crate::i18n::t("Indietro"))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.welcome = Some(step - 1);
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            } else {
                                div().into_any_element()
                            })
                            .child(button("w-next", next_label, true, theme).on_click(
                                cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    if step + 1 >= WELCOME_STEPS {
                                        this.welcome = None;
                                        this.settings.update(cx, |s, cx| {
                                            s.update(cx, |v| v.welcome_done = true)
                                        });
                                        // Skipped over in the Spotify step: once more, then
                                        // it waits in the settings.
                                        use crate::spotify::soloist;
                                        if soloist::refused()
                                            && !soloist::has_key()
                                            && soloist::offer_once()
                                        {
                                            this.spotify.update(cx, |s, cx| s.open_guide(cx));
                                        }
                                    } else {
                                        this.welcome = Some(step + 1);
                                    }
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .into_any_element()
    }

    /// Signing in to Spotify, as it goes; and what to do if Spotify blocks this account.
    fn welcome_spotify(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        use crate::spotify::{Status, soloist, spotify};
        let (status, user) = {
            let s = self.spotify.read(cx);
            (s.status.clone(), s.user_name())
        };
        let (title, line): (SharedString, SharedString) = match &status {
            Status::SignedOut => (
                "Spotify".into(),
                crate::i18n::t("Si apre il browser sulla pagina di Spotify: entri lì, LumiFi non vede la tua password.").into(),
            ),
            Status::SigningIn => (
                crate::i18n::t("Ti aspetto nel browser").into(),
                crate::spotify::core::phase().into(),
            ),
            Status::Connecting => (
                "Spotify".into(),
                crate::i18n::t("Collegamento a Spotify…").into(),
            ),
            Status::SignedIn => (
                match user {
                    Some(name) => crate::tr!("Ciao {name}!", "Hi {name}!", "Olá, {name}!", "Bonjour {name} !", "Hallo {name}!", "¡Hola, {name}!").into(),
                    None => "Spotify".into(),
                },
                crate::i18n::t("Sei collegato. Le tue playlist stanno arrivando.").into(),
            ),
            Status::Failed(error) => (
                crate::i18n::t("Non ci sono riuscito").into(),
                error.clone().into(),
            ),
        };
        let action = match &status {
            Status::SignedOut | Status::Failed(_) => Some(
                button("w-sp-in", crate::i18n::t("Accedi con Spotify"), true, theme)
                    .on_click(|_, _, cx| spotify(cx).update(cx, |s, cx| s.sign_in(cx))),
            ),
            Status::SigningIn => Some(
                button("w-sp-cancel", crate::i18n::t("Annulla"), false, theme)
                    .on_click(|_, _, cx| spotify(cx).update(cx, |s, cx| s.cancel_sign_in(cx))),
            ),
            Status::Connecting | Status::SignedIn => None,
        };
        let blocked = status == Status::SignedIn && soloist::supported() && soloist::refused();
        column()
            .child(h1(crate::i18n::t("Usi Spotify?")))
            .child(p(
                crate::i18n::t("Playlist, brani che ti piacciono e ricerca, tutto dentro LumiFi. Serve Spotify Premium. Se non lo usi, vai avanti: LumiFi va benissimo anche senza."),
                theme,
            ))
            .child(
                div()
                    .p(px(18.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(theme.hairline)
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(round_icon(
                        if status == Status::SignedIn {
                            "check"
                        } else {
                            "note"
                        },
                        theme,
                    ))
                    .child(two_lines(title, line, theme))
                    .children(action.map(|a| a.flex_none())),
            )
            .when(blocked, |d| {
                d.child(
                    div()
                        .p(px(18.))
                        .rounded(px(12.))
                        .bg(theme.accent_soft)
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .child(two_lines(
                            crate::i18n::t("Per il tuo account serve un passo in più"),
                            crate::i18n::t("Spotify non lo lascia suonare dentro altri programmi. Si risolve in 3 minuti, una volta sola."),
                            theme,
                        ))
                        .child(
                            button("w-guide", crate::i18n::t("Guidami"), true, theme)
                                .flex_none()
                                .on_click(|_, _, cx| {
                                    spotify(cx).update(cx, |s, cx| s.open_guide(cx))
                                }),
                        ),
                )
            })
            .into_any_element()
    }

    fn welcome_updates(
        &self,
        value: &Settings,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = |id: &'static str, title: &'static str, hint: &'static str, on: bool| {
            div()
                .id(id)
                .px(px(14.))
                .py(px(12.))
                .rounded(px(10.))
                .border(px(if on { 2. } else { 1. }))
                .border_color(if on { theme.accent } else { theme.hairline })
                .when(on, |d| d.bg(theme.accent_soft))
                .cursor_pointer()
                .flex()
                .child(two_lines(title, hint, theme))
        };
        let choose = |auto: bool| {
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.settings
                    .update(cx, |s, cx| s.update(cx, |v| v.auto_update = auto))
            })
        };
        column()
            .child(h1(crate::i18n::t("Come deve aggiornarsi LumiFi?")))
            .child(p(
                crate::i18n::t("LumiFi è in beta: esce spesso una versione nuova, con correzioni e novità. Musica, playlist e impostazioni restano sempre."),
                theme,
            ))
            .map(|d| {
                if cfg!(any(target_os = "windows", target_os = "macos")) {
                    d.child(
                        card(
                            "w-auto",
                            crate::i18n::t("Automaticamente"),
                            crate::i18n::t("Scaricate in silenzio e installate quando chiudi LumiFi. Non devi pensarci."),
                            value.auto_update,
                        )
                        .on_click(choose(true)),
                    )
                    .child(
                        card(
                            "w-ask",
                            crate::i18n::t("Chiedimi prima"),
                            crate::i18n::t("LumiFi ti avvisa di una nuova versione con il pulsante Aggiorna."),
                            !value.auto_update,
                        )
                        .on_click(choose(false)),
                    )
                } else {
                    d.child(
                        div()
                            .p(px(18.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(theme.hairline)
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(round_icon("download", theme))
                            .child(two_lines(
                                crate::i18n::t("Ti avviso io"),
                                crate::i18n::t("Quando c'è una versione nuova compare Aggiorna in alto: apre la pagina da cui scaricarla, poi la trascini in Applicazioni come la prima volta."),
                                theme,
                            )),
                    )
                }
            })
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(crate::i18n::t("Puoi cambiarlo in Impostazioni › Generale.")),
            )
            .into_any_element()
    }

    /// What is worth knowing before starting.
    fn welcome_tips(&self, theme: &Theme) -> AnyElement {
        let keys = if cfg!(target_os = "macos") {
            "⌘L"
        } else {
            "Ctrl+L"
        };
        let tip = |name: &'static str, title: SharedString, hint: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(round_icon(name, theme))
                .child(two_lines(title, hint, theme))
        };
        column()
            .child(h1(crate::i18n::t("Tutto pronto. Da provare:")))
            .child(tip(
                "minimize",
                crate::tr!("Mini player · {keys}", "Mini player · {keys}", "Mini player · {keys}", "Mini-lecteur · {keys}", "Mini-Player · {keys}", "Mini reproductor · {keys}").into(),
                crate::i18n::t("La libreria diventa una striscia sul desktop. Tasto destro per misura, posizione e skin."),
            ))
            .child(tip(
                "eq",
                crate::i18n::t("Equalizzatore").into(),
                crate::i18n::t("Una curva per ogni uscita audio: cuffie e casse hanno ciascuna la sua."),
            ))
            .child(tip(
                "artist",
                crate::i18n::t("Jam: ascoltate insieme").into(),
                crate::i18n::t("Dal pulsante Jam nel player: dai il codice a un amico e sentite la stessa musica, ognuno a casa sua."),
            ))
            .child(tip(
                "devices",
                crate::i18n::t("Telefono, casse e TV").into(),
                crate::i18n::t("Con Spotify, dall'icona dei dispositivi passi la musica da uno all'altro."),
            ))
            .into_any_element()
    }
}

fn column() -> gpui::Div {
    div().flex().flex_col().gap(px(14.))
}

fn h1(text: &'static str) -> gpui::Div {
    div()
        .text_size(px(22.))
        .font_weight(FontWeight::BOLD)
        .child(text)
}

fn p(text: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .text_size(px(13.5))
        .line_height(px(20.))
        .text_color(theme.muted)
        .child(text)
}

fn two_lines(
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    theme: &Theme,
) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(12.5))
                .line_height(px(18.))
                .text_color(theme.muted)
                .child(hint.into()),
        )
}

fn round_icon(name: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .size(px(40.))
        .flex_none()
        .rounded_full()
        .bg(theme.accent_soft)
        .flex()
        .items_center()
        .justify_center()
        .child(icon(name, 18., theme.accent_text))
}

/// A dark veil over the window with its content centred.
pub(super) fn modal_backdrop(theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let _ = theme;
    div()
        .id("modal-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .bg(gpui::rgba(0x08080a9e))
        .flex()
        .items_center()
        .justify_center()
}

pub(super) fn button(
    id: &'static str,
    label: impl Into<SharedString>,
    accent: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(38.))
        .px(px(18.))
        .flex()
        .items_center()
        .rounded(px(9.))
        .cursor_pointer()
        .when(accent, |d| {
            d.bg(theme.accent)
                .text_color(theme.on_accent)
                .font_weight(FontWeight::BOLD)
        })
        .when(!accent, |d| {
            d.border_1()
                .border_color(theme.hairline_strong)
                .hover(|d| d.bg(theme.hover))
        })
        .child(label.into())
}
