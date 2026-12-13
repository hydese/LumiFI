//! Settings › Aspetto: the library's theme (LumiFi's own, ready-made ones, `.lumitheme` files),
//! the accent from the family palette, and what reads badly.

use crate::zoom::px;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, SharedString, StatefulInteractiveElement, Styled, div, prelude::*, rgb,
};

use super::{SettingsPage, group, outline_button};
use crate::settings::Settings;
use crate::theme::Theme;
use crate::themes::{self, FAMILY, PRESETS};
use crate::widgets::icon;
use crate::widgets::radio;

/// A small picture of a theme: sidebar, background, a card and the accent.
fn swatch(t: &Theme) -> AnyElement {
    div()
        .w_full()
        .h(px(64.))
        .rounded(px(8.))
        .overflow_hidden()
        .border_1()
        .border_color(t.hairline)
        .bg(t.ground)
        .flex()
        .child(div().w(px(26.)).h_full().bg(t.sidebar))
        .child(
            div()
                .flex_1()
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(div().w(px(46.)).h(px(6.)).rounded(px(3.)).bg(t.text))
                .child(div().w(px(30.)).h(px(5.)).rounded(px(3.)).bg(t.muted))
                .child(
                    div()
                        .flex()
                        .gap(px(5.))
                        .child(div().size(px(18.)).rounded(px(4.)).bg(t.surface))
                        .child(div().size(px(18.)).rounded(px(4.)).bg(t.surface))
                        .child(div().size(px(10.)).mt(px(4.)).rounded_full().bg(t.accent)),
                ),
        )
        .into_any_element()
}

impl SettingsPage {
    fn import_theme(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::t("Importa").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| match themes::install(&path) {
                Ok(id) => {
                    this.theme_problem = None;
                    this.change(cx, |v| v.library_theme = format!("file:{id}"));
                }
                Err(e) => {
                    this.theme_problem = Some(format!("{e:#}").into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn export_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        let folder = dirs::document_dir().unwrap_or_else(std::env::temp_dir);
        let answer = cx.prompt_for_new_path(&folder, Some(crate::i18n::t("Il mio tema.lumitheme")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = answer.await else {
                return;
            };
            if path.extension().is_none_or(|e| e != "lumitheme") {
                path.set_extension("lumitheme");
            }
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| crate::i18n::t("Il mio tema").into());
            let file = themes::export(&theme, &name);
            let result = serde_json::to_string_pretty(&file)
                .map_err(anyhow::Error::from)
                .and_then(|text| Ok(std::fs::write(&path, text)?));
            let _ = this.update(cx, |this, cx| {
                this.theme_problem = result.err().map(|e| {
                    SharedString::from(crate::tr!(
                        "Non riesco a salvare il tema: {e}",
                        "Can't save the theme: {e}"
                    ))
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn themes_block(
        &self,
        value: &Settings,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chosen = value.library_theme.clone();
        let accent = value.accent.clone();
        // Each theme drawn as it would look.
        let base_for = |dark: bool| if dark { Theme::dark() } else { Theme::light() };
        let mut cards: Vec<(String, String, Theme, bool)> = vec![(
            String::new(),
            crate::i18n::t("LumiFi").to_owned(),
            themes::styled(*theme, "", &accent),
            false,
        )];
        // LumiFi's own follows Sistema / Chiaro / Scuro: draw it as it is now.
        if !chosen.is_empty() {
            cards[0].2 = themes::styled(base_for(theme.dark), "", &accent);
        }
        for preset in &PRESETS {
            cards.push((
                preset.id.to_owned(),
                crate::i18n::t(preset.name).to_owned(),
                themes::styled(base_for(preset.dark), preset.id, &accent),
                false,
            ));
        }
        for (id, file) in themes::installed() {
            let key = format!("file:{id}");
            cards.push((
                key.clone(),
                file.name.clone(),
                themes::styled(base_for(file.base == "dark"), &key, &accent),
                true,
            ));
        }
        let grid = div()
            .flex()
            .flex_wrap()
            .gap(px(12.))
            .children(cards.into_iter().map(|(key, name, look, removable)| {
                let selected = key == chosen;
                let pick = key.clone();
                let remove = key.strip_prefix("file:").map(str::to_owned);
                div()
                    .id(SharedString::from(format!("theme-{key}")))
                    .w(px(150.))
                    .p(px(8.))
                    .rounded(px(10.))
                    .border_1()
                    .when(selected, |d| {
                        d.border_color(theme.accent).bg(theme.accent_soft)
                    })
                    .when(!selected, |d| {
                        d.border_color(theme.hairline).hover(|d| d.bg(theme.hover))
                    })
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(swatch(&look))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(radio(selected, theme))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .when(removable, |d| {
                                d.child(
                                    div()
                                        .id(SharedString::from(format!("theme-remove-{key}")))
                                        .size(px(20.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(5.))
                                        .hover(|d| d.bg(theme.hover))
                                        .child(icon("trash", 12., theme.muted))
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(id) = &remove {
                                                    themes::remove(id);
                                                    let gone = format!("file:{id}");
                                                    this.change(cx, |v| {
                                                        if v.library_theme == gone {
                                                            v.library_theme.clear();
                                                        }
                                                    });
                                                }
                                            },
                                        )),
                                )
                            }),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let pick = pick.clone();
                        this.change(cx, |v| v.library_theme = pick)
                    }))
            }));
        // The accent.
        let accents = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .id("accent-default")
                    .h(px(28.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(14.))
                    .border_1()
                    .border_color(if accent.is_empty() {
                        theme.accent
                    } else {
                        theme.hairline
                    })
                    .text_size(px(12.))
                    .cursor_pointer()
                    .hover(|d| d.bg(theme.hover))
                    .child(crate::i18n::t("Del tema"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.change(cx, |v| v.accent.clear())
                    })),
            )
            .children(FAMILY.iter().map(|color| {
                let selected = accent == color.name;
                let name = color.name;
                div()
                    .id(SharedString::from(format!("accent-{name}")))
                    .size(px(28.))
                    .rounded_full()
                    .border_2()
                    .border_color(if selected {
                        theme.text
                    } else {
                        gpui::transparent_black().into()
                    })
                    .p(px(3.))
                    .cursor_pointer()
                    .child(div().size_full().rounded_full().bg(rgb(color.fill)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.change(cx, |v| v.accent = name.to_owned())
                    }))
            }));
        let problems = themes::problems(theme);
        let fixed_base = themes::base_of(&chosen);
        let exported = *theme;
        let mut rows: Vec<AnyElement> = vec![
            div()
                .p(px(14.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(grid)
                .when_some(fixed_base, |d, dark| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .child(if dark {
                                crate::i18n::t("Questo tema è sempre scuro: \"Tema\" qui sopra vale per il tema LumiFi.")
                            } else {
                                crate::i18n::t("Questo tema è sempre chiaro: \"Tema\" qui sopra vale per il tema LumiFi.")
                            }),
                    )
                })
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            outline_button("theme-import", crate::i18n::t("Importa tema…"), theme)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.import_theme(cx))),
                        )
                        .child(
                            outline_button("theme-export", crate::i18n::t("Esporta il tema attuale…"), theme).on_click(
                                cx.listener(move |this, _: &ClickEvent, _, cx| this.export_theme(exported, cx)),
                            ),
                        )
                        .child(
                            outline_button("theme-folder", crate::i18n::t("Apri la cartella dei temi"), theme).on_click(
                                |_, _, cx| {
                                    let folder = themes::folder();
                                    let _ = std::fs::create_dir_all(&folder);
                                    cx.open_with_system(&folder);
                                },
                            ),
                        ),
                )
                .when_some(self.theme_problem.clone(), |d, problem| {
                    d.child(div().text_size(px(12.)).text_color(theme.accent_text).child(problem))
                })
                .into_any_element(),
            div()
                .px(px(14.))
                .py(px(12.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(div().child(crate::i18n::t("Colore d'accento")))
                .child(accents)
                .into_any_element(),
        ];
        if !problems.is_empty() {
            rows.push(
                div()
                    .px(px(14.))
                    .py(px(12.))
                    .flex()
                    .gap(px(10.))
                    .child(icon("info", 15., theme.accent_text))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .text_size(px(12.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::i18n::t("Contrasto basso")),
                            )
                            .children(
                                problems
                                    .into_iter()
                                    .map(|p| div().text_color(theme.muted).child(p)),
                            ),
                    )
                    .into_any_element(),
            );
        }
        group(crate::i18n::t("Tema della libreria"), theme, rows)
    }
}
