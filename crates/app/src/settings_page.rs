//! The settings, as in the approved design (and like LumiPDF), shown as a page of the library
//! window: sections on the left, grouped rows on the right. Things that do not exist yet are shown with an "In arrivo" label
//! and do nothing, instead of pretending to work.

mod colour_picker;
mod themes_block;

use crate::zoom::px;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    Window, div, prelude::*,
};
use lumifi_engine::output::{DeviceInfo, list_devices};

use crate::library::{Library, library};
use crate::playback::playback;
use crate::settings::{GainMode, Settings, SettingsModel, StartWith, settings};
use crate::theme::{Theme, ThemeMode};
use crate::updates::{Install, UpdateState, updates};
use crate::widgets::{badge, icon, logo, radio, segment, segments, switch};

const REPOSITORY: &str = "https://github.com/hydese/LumiFI";
const RELEASES: &str = "https://github.com/hydese/LumiFI/releases";
const AUTHOR: &str = "https://github.com/hydese";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    General,
    Audio,
    Library,
    Equalizer,
    Services,
    Appearance,
    About,
}

impl Section {
    const ALL: [Section; 7] = [
        Section::General,
        Section::Appearance,
        Section::Audio,
        Section::Library,
        Section::Equalizer,
        Section::Services,
        Section::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::General => crate::i18n::t("Generale"),
            Section::Audio => crate::i18n::t("Audio"),
            Section::Library => crate::i18n::t("Libreria"),
            Section::Equalizer => crate::i18n::t("Equalizzatore"),
            Section::Services => crate::i18n::t("Servizi"),
            Section::Appearance => crate::i18n::t("Aspetto"),
            Section::About => crate::i18n::t("Informazioni"),
        }
    }
}

/// Asks the library window to leave the settings.
pub struct BackToLibrary;

impl gpui::EventEmitter<BackToLibrary> for SettingsPage {}

pub struct SettingsPage {
    section: Section,
    settings: Entity<SettingsModel>,
    library: Entity<Library>,
    /// Output devices, read once when the window opens (and on "Aggiorna").
    devices: Option<Vec<DeviceInfo>>,
    /// The equalizer, the same panel as in its own window.
    eq: Entity<crate::eq_panel::EqPanel>,
    /// The installed skins, read from disk when the page opens and after each change.
    skins: std::collections::BTreeMap<String, Result<crate::skin::Skin, crate::skin::SkinError>>,
    /// The last problem installing a skin.
    skin_problem: Option<SharedString>,
    /// A theme that could not be imported or saved.
    theme_problem: Option<SharedString>,
    /// The colour being chosen, with its sliders open.
    picker: Option<colour_picker::Picker>,
    /// The list of languages is open.
    language_open: bool,
    /// It opens upwards: there is no room for it under its button.
    language_up: bool,
    _subscriptions: Vec<gpui::Subscription>,
}

impl SettingsPage {
    pub fn new(section: Section, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = settings(cx);
        let library = library(cx);
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe(&crate::spotify::spotify(cx), |_, _, cx| cx.notify()),
            cx.observe(&settings, |_, _, cx| cx.notify()),
            cx.observe(&library, |_, _, cx| cx.notify()),
            cx.observe(&playback(cx), |_, _, cx| cx.notify()),
            cx.observe(&crate::skin::active(cx), |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            section,
            settings,
            library,
            devices: None,
            eq: cx.new(|cx| crate::eq_panel::EqPanel::new(false, cx)),
            skins: crate::skin::installed(),
            skin_problem: None,
            theme_problem: None,
            picker: None,
            language_open: false,
            language_up: false,
            _subscriptions: subscriptions,
        };
        this.refresh_devices(cx);
        this
    }

    pub fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        cx.notify();
    }

    fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        let job = cx.background_spawn(async { list_devices().unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let devices = job.await;
            let _ = this.update(cx, |this, cx| {
                this.devices = Some(devices);
                cx.notify();
            });
        })
        .detach();
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.settings.update(cx, |s, cx| s.update(cx, change));
    }

    fn choose_skin(&mut self, folder: String, cx: &mut Context<Self>) {
        self.change(cx, |v| {
            v.skin = folder;
            v.skin_folder = None;
        });
        crate::skin::active(cx).update(cx, |a, cx| a.reload(cx));
    }

    fn install_skin(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(crate::i18n::t("Installa").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let mut last = None;
                let mut problem = None;
                for path in &paths {
                    match crate::skin::install(path) {
                        Ok(folder) => last = Some(folder),
                        Err(e) => problem = Some(e.0),
                    }
                }
                this.skin_problem = problem.map(Into::into);
                this.skins = crate::skin::installed();
                if let Some(folder) = last {
                    this.choose_skin(folder, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn creator_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(crate::i18n::t("Usa questa cartella").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.change(cx, |v| v.skin_folder = Some(folder));
            });
        })
        .detach();
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        let folders = self.settings.read(cx).value.folders.clone();
        self.library.update(cx, |l, cx| l.rescan(folders, cx));
    }

    fn add_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some(crate::i18n::t("Aggiungi").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await {
                let _ = this.update(cx, |this, cx| {
                    this.change(cx, |v| {
                        for path in paths {
                            if !v.folders.contains(&path) {
                                v.folders.push(path);
                            }
                        }
                    });
                    this.rescan(cx);
                });
            }
        })
        .detach();
    }

    fn set_output(&mut self, device: Option<String>, cx: &mut Context<Self>) {
        if self.settings.read(cx).value.output_device == device {
            return;
        }
        self.change(cx, |v| v.output_device = device);
        playback(cx).update(cx, |p, cx| p.reload_output(cx));
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_page(window, cx)
    }
}

impl SettingsPage {
    /// The page as an element, for the library window to place directly in its layout. As in
    /// LumiPDF: the list of sections and the content form one block, at most 1040 points wide,
    /// centred in the window; the list stays put while the content scrolls.
    pub fn render_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(window, cx);
        let available = crate::zoom::width(window);
        let block = available.min(1040.0);
        // Explicit widths: inside a scroll area a "max width" alone lets rows shrink to their
        // text.
        let content_width = (block - 64.0 - NAV_WIDTH - 32.0).max(360.0);
        let value = self.settings.read(cx).value.clone();
        let page = match self.section {
            Section::General => self.general(&value, &theme, cx),
            Section::Audio => self.audio(&value, &theme, cx),
            Section::Library => self.library_page(&value, &theme, cx),
            Section::Equalizer => self.eq.update(cx, |p, cx| p.render_panel(window, cx)),
            Section::Services => services(&theme, cx),
            Section::Appearance => self.appearance(&value, &theme, cx),
            Section::About => about(&theme, cx),
        };
        div()
            .size_full()
            .flex()
            .justify_center()
            .bg(theme.ground)
            .text_color(theme.text)
            .text_size(px(13.))
            .child(
                div()
                    .w(px(block))
                    .h_full()
                    .px(px(32.))
                    .flex()
                    .gap(px(32.))
                    .child(self.nav(&theme, cx))
                    .child(
                        div()
                            .id("settings-page")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .track_scroll(&crate::library_window::autoscroll::keyed(
                                "settings-page",
                            ))
                            .child(
                                div()
                                    .w(px(content_width))
                                    .pt(px(32.))
                                    .pb(px(48.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(20.))
                                    .child(page),
                            ),
                    ),
            )
            .into_any_element()
    }
}

const NAV_WIDTH: f32 = 220.0;

impl Section {
    /// The icon and the colour of its square, as in LumiPDF.
    fn icon(self) -> (&'static str, u32) {
        match self {
            Section::General => ("settings", 0x3d6bf0),
            Section::Appearance => ("sun", 0x7a5af5),
            Section::Audio => ("volume", 0xF0613D),
            Section::Library => ("folder", 0x2f9be8),
            Section::Equalizer => ("eq", 0xf0a020),
            Section::Services => ("plug", 0x34a853),
            Section::About => ("info", 0x8e8e93),
        }
    }
}

// Building blocks ---------------------------------------------------------------------------

fn title(text: &'static str) -> impl IntoElement {
    div()
        .mb(px(4.))
        .font_family(crate::theme::title_font())
        .text_size(px(22.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

/// A labelled group of rows.
fn group(label: &'static str, theme: &Theme, rows: Vec<AnyElement>) -> AnyElement {
    let mut frame = div()
        .w_full()
        .rounded(px(12.))
        .bg(theme.surface)
        .border_1()
        .border_color(theme.hairline)
        .when(!theme.dark, |d| d.shadow_sm())
        .overflow_hidden()
        .flex()
        .flex_col();
    for (i, row) in rows.into_iter().enumerate() {
        frame = frame.child(
            div()
                .w_full()
                .when(i > 0, |d| d.border_t_1().border_color(theme.hairline))
                .child(row),
        );
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .when(!label.is_empty(), |d| {
            d.child(
                div()
                    .px(px(4.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.muted)
                    .child(label),
            )
        })
        .child(frame)
        .into_any_element()
}

/// A row with a title, a hint under it and a control on the right.
fn row(
    title: impl Into<SharedString>,
    hint: Option<&'static str>,
    control: impl IntoElement,
    theme: &Theme,
) -> gpui::Div {
    div()
        .w_full()
        .px(px(18.))
        .py(px(12.))
        .min_h(px(48.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().child(title.into()))
                .when_some(hint, |d, hint| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .line_height(px(17.))
                            .child(hint),
                    )
                }),
        )
        .child(div().flex_none().child(control))
}

fn outline_button(
    id: &'static str,
    label: &'static str,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme.hairline)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|d| d.bg(theme.hover))
        .child(label)
}

impl SettingsPage {
    fn nav(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(NAV_WIDTH))
            .flex_none()
            .pt(px(32.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(Section::ALL.iter().map(|&section| {
                let active = section == self.section;
                let (icon_name, color) = section.icon();
                div()
                    .id(section.label())
                    .h(px(34.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(if active { theme.text } else { theme.muted })
                    .when(active, |d| {
                        d.bg(theme.pressed).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| d.hover(|d| d.bg(theme.hover)))
                    .child(
                        div()
                            .size(px(22.))
                            .flex_none()
                            .rounded(px(6.))
                            .bg(gpui::rgb(color))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(icon_name, 13., gpui::rgb(0xffffff))),
                    )
                    .child(section.label())
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.show(section, cx)),
                    )
            }))
    }

    // Generale --------------------------------------------------------------------------------

    fn general(&self, value: &Settings, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let version = crate::updates::current_label();
        let start = value.start_with;
        let auto_update = value.auto_update;
        let resume = value.resume;
        let beta = value.beta;
        let check_updates = value.check_updates;
        let update_state = updates(cx).read(cx).state.clone();
        let (install, can_install) = {
            let u = updates(cx).read(cx);
            (u.install.clone(), u.can_install())
        };
        let update_status: SharedString = match &update_state {
            UpdateState::Idle => crate::i18n::t("Non ancora controllato").into(),
            UpdateState::Checking => crate::i18n::t("Controllo in corso…").into(),
            UpdateState::UpToDate { checked_at } => crate::tr!(
                "Hai l'ultima versione · controllato {checked_at}",
                "You have the latest version · checked {checked_at}",
                "Você tem a versão mais recente · verificado {checked_at}",
                "Vous avez la dernière version · vérifié {checked_at}",
                "Du hast die neueste Version · geprüft {checked_at}",
                "Tienes la última versión · comprobado {checked_at}"
            )
            .into(),
            UpdateState::Available(release) => match &install {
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
                Install::Ready(_) if auto_update => crate::i18n::t(
                    "Scaricato. Si installa quando chiudi LumiFi, oppure riavvia ora.",
                )
                .into(),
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
                Install::None => crate::tr!(
                    "È disponibile LumiFi {}",
                    "LumiFi {} is available",
                    "LumiFi {} está disponível",
                    "LumiFi {} est disponible",
                    "LumiFi {} ist verfügbar",
                    "LumiFi {} está disponible",
                    crate::updates::label(&release.version)
                )
                .into(),
            },
            UpdateState::Failed => {
                crate::i18n::t("Non riesco a raggiungere GitHub. Riprova più tardi.").into()
            }
        };
        let update_button = if matches!(update_state, UpdateState::Available(_))
            && can_install
            && matches!(install, Install::Ready(_))
        {
            outline_button(
                "update-restart",
                crate::i18n::t("Riavvia per aggiornare"),
                theme,
            )
            .bg(theme.accent)
            .text_color(theme.on_accent)
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(|_, _, cx| cx.defer(crate::updates::restart_now))
        } else if matches!(update_state, UpdateState::Available(_)) {
            outline_button("update-now", crate::i18n::t("Aggiorna"), theme)
                .bg(theme.accent)
                .text_color(theme.on_accent)
                .font_weight(FontWeight::SEMIBOLD)
                .on_click(|_, _, cx| updates(cx).update(cx, |u, cx| u.set_dialog(true, cx)))
        } else {
            outline_button("check-now", crate::i18n::t("Cerca ora"), theme).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    let beta = this.settings.read(cx).value.beta;
                    updates(cx).update(cx, |u, cx| u.check(beta, cx));
                },
            ))
        };
        let install_card = |name: &'static str, hint: &'static str, selected: bool| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .gap(px(10.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(9.))
                .border_1()
                .border_color(theme.hairline)
                .items_start()
                .child(radio(selected, theme).mt(px(2.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                        .child(div().text_size(px(12.)).text_color(theme.muted).child(hint)),
                )
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(title(crate::i18n::t("Generale")))
            .child(group(
                crate::i18n::t("Aggiornamenti"),
                theme,
                vec![
                    div()
                        .px(px(18.))
                        .py(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .child(logo(36., theme))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(version))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted)
                                        .child(update_status),
                                ),
                        )
                        .child(update_button)
                        .into_any_element(),
                    row(
                        crate::i18n::t("Cerca aggiornamenti all'avvio"),
                        Some(crate::i18n::t("LumiFi controlla su GitHub se c'è una versione nuova, all'avvio e ogni qualche ora.")),
                        switch(check_updates, theme).id("check-updates").on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| this.change(cx, |v| v.check_updates = !v.check_updates),
                        )),
                        theme,
                    )
                    .into_any_element(),
                    // On a beta build every beta comes anyway, until the 1.0.
                    if crate::updates::is_beta() {
                        row(
                            crate::i18n::t("Versioni beta"),
                            Some(crate::i18n::t("Stai usando una beta: ricevi tutte le nuove beta finché non esce la 1.0.")),
                            switch(true, theme).opacity(0.5),
                            theme,
                        )
                        .into_any_element()
                    } else {
                    row(
                        crate::i18n::t("Versioni beta"),
                        Some(crate::i18n::t("Ricevi le novità prima degli altri. Possono avere qualche difetto; torni alla versione stabile quando vuoi.")),
                        switch(beta, theme).id("beta").on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.change(cx, |v| v.beta = !v.beta);
                                let beta = this.settings.read(cx).value.beta;
                                updates(cx).update(cx, |u, cx| u.check(beta, cx));
                            },
                        )),
                        theme,
                    )
                    .into_any_element()
                    },
                    div()
                        .px(px(18.))
                        .py(px(12.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .child(crate::i18n::t("Come installare le nuove versioni"))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted)
                                        .child(crate::i18n::t("Quando c'è una versione nuova.")),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(
                                    install_card(
                                        crate::i18n::t("Automaticamente"),
                                        crate::i18n::t("Scaricati in background e installati quando chiudi LumiFi."),
                                        auto_update,
                                    )
                                    .id("update-auto")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.change(cx, |v| v.auto_update = true);
                                        updates(cx).update(cx, |u, cx| {
                                            if u.can_install() {
                                                u.download(cx);
                                            }
                                        });
                                    })),
                                )
                                .child(
                                    install_card(
                                        crate::i18n::t("Chiedimi prima"),
                                        crate::i18n::t("LumiFi ti avvisa e scegli tu quando."),
                                        !auto_update,
                                    )
                                    .id("update-ask")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.change(cx, |v| v.auto_update = false)
                                    })),
                                ),
                        )
                        .into_any_element(),
                ],
            ))
            .child(group(
                "",
                theme,
                vec![
                    row(
                        crate::i18n::t("Lingua"),
                        Some(crate::i18n::t("L'interfaccia di LumiFi. Sistema segue la lingua del computer.")),
                        self.language_menu(&value.language, theme, cx),
                        theme,
                    )
                    .into_any_element(),
                ],
            ))
            .child(group(
                crate::i18n::t("Avvio"),
                theme,
                vec![
                    row(
                        crate::i18n::t("All'apertura mostra"),
                        None,
                        segments(theme)
                            .child(
                                segment(
                                    "start-library",
                                    crate::i18n::t("Libreria"),
                                    start == StartWith::Library,
                                    theme,
                                )
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, _, cx| {
                                        this.change(cx, |v| v.start_with = StartWith::Library)
                                    },
                                )),
                            )
                            .child(
                                segment(
                                    "start-mini",
                                    crate::i18n::t("Mini player"),
                                    start == StartWith::Mini,
                                    theme,
                                )
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, _, cx| {
                                        this.change(cx, |v| v.start_with = StartWith::Mini)
                                    },
                                )),
                            ),
                        theme,
                    )
                    .into_any_element(),
                    row(
                        crate::i18n::t("Riprendi da dove eri"),
                        Some(crate::i18n::t("All'avvio ritrovi l'ultimo brano e la coda, in pausa.")),
                        switch(resume, theme).id("resume").on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| this.change(cx, |v| v.resume = !v.resume),
                        )),
                        theme,
                    )
                    .into_any_element(),
                ],
            ))
            .into_any_element()
    }

    // Audio -----------------------------------------------------------------------------------

    fn audio(&self, value: &Settings, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let chosen = value.output_device.clone();
        let devices = self.devices.clone().unwrap_or_default();
        let default_name = devices
            .iter()
            .find(|d| d.is_default)
            .map(|d| {
                crate::tr!(
                    "ora: {}",
                    "now: {}",
                    "agora: {}",
                    "actuel : {}",
                    "jetzt: {}",
                    "ahora: {}",
                    d.name
                )
            })
            .unwrap_or_default();
        let device_row = |id: SharedString,
                          name: SharedString,
                          note: String,
                          selected: bool,
                          device: Option<String>,
                          cx: &mut Context<Self>| {
            div()
                .id(gpui::ElementId::Name(id))
                .px(px(18.))
                .min_h(px(44.))
                .flex()
                .items_center()
                .gap(px(12.))
                .cursor_pointer()
                .hover(|d| d.bg(theme.hover))
                .child(radio(selected, theme))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .truncate()
                        .child(note),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_output(device.clone(), cx)
                }))
                .into_any_element()
        };
        let mut outputs = vec![device_row(
            "out-system".into(),
            crate::i18n::t("Segui il sistema").into(),
            default_name,
            chosen.is_none(),
            None,
            cx,
        )];
        for (i, device) in devices.iter().enumerate() {
            let selected = chosen.as_deref() == Some(device.name.as_str());
            outputs.push(device_row(
                format!("out-{i}").into(),
                device.name.clone().into(),
                String::new(),
                selected,
                Some(device.name.clone()),
                cx,
            ));
        }
        if self.devices.is_none() {
            outputs.push(
                row(crate::i18n::t("Cerco i dispositivi…"), None, div(), theme).into_any_element(),
            );
        }
        let show_quality = value.show_quality;
        let gain = value.replaygain;
        let gain_segment =
            |id: &'static str, label: &'static str, mode: GainMode, cx: &mut Context<Self>| {
                segment(id, label, gain == mode, theme).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| this.change(cx, |v| v.replaygain = mode),
                ))
            };
        let stream_note: Option<SharedString> =
            playback(cx)
                .read(cx)
                .output_description()
                .map(|(device, rate)| {
                    let khz = rate as f32 / 1000.0;
                    let khz = if khz.fract() == 0.0 {
                        format!("{khz:.0}")
                    } else {
                        format!("{khz:.1}").replace('.', ",")
                    };
                    crate::tr!(
                        "Ora: {device} a {khz} kHz.",
                        "Now: {device} at {khz} kHz.",
                        "Agora: {device} a {khz} kHz.",
                        "Actuellement : {device} à {khz} kHz.",
                        "Jetzt: {device} mit {khz} kHz.",
                        "Ahora: {device} a {khz} kHz."
                    )
                    .into()
                });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(title(crate::i18n::t("Audio")))
                    .child(
                        outline_button("refresh-devices", crate::i18n::t("Aggiorna dispositivi"), theme).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.refresh_devices(cx)),
                        ),
                    ),
            )
            .child(group(crate::i18n::t("Uscita"), theme, outputs))
            .children(stream_note.map(|note| {
                div()
                    .mt(px(-10.))
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(note)
            }))
            .child(group(
                crate::i18n::t("Riproduzione"),
                theme,
                vec![
                    row(
                        crate::i18n::t("Adatta la frequenza al brano"),
                        Some(crate::i18n::t("Il dispositivo passa alla frequenza di ogni file, che arriva così com'è. Se non può, LumiFi converte con un ricampionatore di alta qualità. Spento, l'uscita resta alla frequenza del sistema. Vale dal brano successivo.")),
                        switch(value.match_rate, theme).id("match-rate").on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.change(cx, |v| v.match_rate = !v.match_rate)
                            },
                        )),
                        theme,
                    )
                    .into_any_element(),
                    row(
                        crate::i18n::t("Riproduzione senza pause"),
                        Some(crate::i18n::t("Niente silenzio tra i brani di un album dal vivo o di un concept. Con la dissolvenza accesa è sempre attiva.")),
                        switch(value.gapless, theme).id("gapless").on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.change(cx, |v| v.gapless = !v.gapless)
                            },
                        )),
                        theme,
                    )
                    .into_any_element(),
                    row(
                        crate::i18n::t("Dissolvenza tra i brani"),
                        Some(crate::i18n::t("La fine di un brano sfuma nell'inizio del successivo. Vale dal prossimo cambio di brano.")),
                        {
                            let current = value.crossfade;
                            let mut choices = segments(theme);
                            for (id, label, secs) in [
                                ("xf-0", crate::i18n::t("No"), 0u8),
                                ("xf-3", crate::i18n::t("3 s"), 3),
                                ("xf-6", crate::i18n::t("6 s"), 6),
                                ("xf-9", crate::i18n::t("9 s"), 9),
                                ("xf-12", crate::i18n::t("12 s"), 12),
                            ] {
                                choices = choices.child(
                                    segment(id, label, current == secs, theme).on_click(
                                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                                            this.change(cx, |v| v.crossfade = secs)
                                        }),
                                    ),
                                );
                            }
                            choices
                        },
                        theme,
                    )
                    .into_any_element(),
                    row(
                        crate::i18n::t("Mostra formato e qualità"),
                        Some(crate::i18n::t("Indica nel player il formato del file, ad esempio FLAC 24/96.")),
                        switch(show_quality, theme).id("quality").on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.change(cx, |v| v.show_quality = !v.show_quality)
                            },
                        )),
                        theme,
                    )
                    .into_any_element(),
                    row(
                        crate::i18n::t("Normalizzazione del volume (ReplayGain)"),
                        Some(crate::i18n::t("Brani e album suonano allo stesso volume, senza schiacciare la dinamica. Usa i valori scritti nei file; vale dal brano successivo.")),
                        segments(theme)
                            .child(gain_segment("rg-off", crate::i18n::t("Spenta"), GainMode::Off, cx))
                            .child(gain_segment("rg-track", crate::i18n::t("Brano"), GainMode::Track, cx))
                            .child(gain_segment("rg-album", crate::i18n::t("Album"), GainMode::Album, cx)),
                        theme,
                    )
                    .into_any_element(),
                ],
            ))
            .into_any_element()
    }

    // Libreria --------------------------------------------------------------------------------

    fn library_page(&self, value: &Settings, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let library = self.library.read(cx);
        let data = library.data();
        let scan = library.scan_progress();
        let mut rows: Vec<AnyElement> = value
            .folders
            .iter()
            .enumerate()
            .map(|(i, folder)| {
                div()
                    .px(px(18.))
                    .min_h(px(44.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon("folder", 15., theme.muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(folder.display().to_string()),
                    )
                    .child(
                        div()
                            .id(("remove-folder", i))
                            .size(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|d| d.bg(theme.hover))
                            .child(icon("close", 12., theme.muted))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.change(cx, |v| {
                                    if i < v.folders.len() {
                                        v.folders.remove(i);
                                    }
                                });
                                this.rescan(cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        if rows.is_empty() {
            rows.push(
                row(
                    crate::i18n::t("Nessuna cartella"),
                    Some(crate::i18n::t("Aggiungi la cartella dove tieni la musica.")),
                    div(),
                    theme,
                )
                .into_any_element(),
            );
        }
        let status = match scan {
            Some((read, found)) if found > 0 => {
                crate::tr!(
                    "Sto leggendo la libreria: {read} di {found}",
                    "Reading the library: {read} of {found}",
                    "Lendo a biblioteca: {read} de {found}",
                    "Lecture de la bibliothèque : {read} sur {found}",
                    "Bibliothek wird gelesen: {read} von {found}",
                    "Leyendo la biblioteca: {read} de {found}"
                )
            }
            Some(_) => crate::i18n::t("Cerco la musica…").to_owned(),
            None => crate::tr!(
                "{} brani · {} album · {} artisti",
                "{} songs · {} albums · {} artists",
                "{} músicas · {} álbuns · {} artistas",
                "{} titres · {} albums · {} artistes",
                "{} Songs · {} Alben · {} Künstler",
                "{} canciones · {} álbumes · {} artistas",
                data.tracks.len(),
                data.albums.len(),
                data.artists.len()
            ),
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(title(crate::i18n::t("Libreria")))
            .child(group(crate::i18n::t("Cartelle della musica"), theme, rows))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        outline_button("add-folder", crate::i18n::t("Aggiungi cartella…"), theme)
                            .child(icon("plus", 13., theme.text))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.add_folder(cx))),
                    )
                    .child(
                        outline_button("rescan", crate::i18n::t("Aggiorna la libreria"), theme)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.rescan(cx))),
                    )
                    .child(div().flex_1())
                    .child(div().text_size(px(12.)).text_color(theme.muted).child(status)),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(crate::i18n::t("Le cartelle possono stare sul disco interno, su un disco esterno o su un NAS. I brani doppi (stesso titolo, artista e durata) compaiono una volta sola.")),
            )
            .into_any_element()
    }

    // Aspetto ---------------------------------------------------------------------------------

    fn appearance(&self, value: &Settings, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let mode = value.theme;
        let on_top = value.always_on_top;
        let theme_segment = |id: &'static str,
                             label: &'static str,
                             m: ThemeMode,
                             cx: &mut Context<Self>| {
            segment(id, label, mode == m, theme).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.change(cx, |v| v.theme = m)),
            )
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(title(crate::i18n::t("Aspetto")))
            .child(group(
                "",
                theme,
                vec![
                    row(
                        crate::i18n::t("Tema"),
                        None,
                        segments(theme)
                            .child(theme_segment("theme-system", crate::i18n::t("Sistema"), ThemeMode::System, cx))
                            .child(theme_segment("theme-light", crate::i18n::t("Chiaro"), ThemeMode::Light, cx))
                            .child(theme_segment("theme-dark", crate::i18n::t("Scuro"), ThemeMode::Dark, cx)),
                        theme,
                    )
                    .into_any_element(),
                    row(
                        crate::i18n::t("Colore della copertina dietro la libreria"),
                        Some(crate::i18n::t("Il colore della canzone in ascolto, anche nel mini player. Spento lascia i colori del tema. La barra del player segue la stessa intensità.")),
                        {
                            let level = value.cover_glow;
                            let mut choices = segments(theme);
                            for (id, label, l) in [
                                ("glow-off", crate::i18n::t("Spento"), 0u8),
                                ("glow-soft", crate::i18n::t("Tenue"), 1),
                                ("glow-normal", crate::i18n::t("Normale"), 2),
                                ("glow-strong", crate::i18n::t("Forte"), 3),
                            ] {
                                choices = choices.child(segment(id, label, level == l, theme).on_click(
                                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.change(cx, |v| {
                                            // Off means off for the bar too; its own switch can
                                            // put it back.
                                            if (l == 0) != (v.cover_glow == 0) {
                                                v.bar_colour = l > 0;
                                            }
                                            v.cover_glow = l
                                        })
                                    }),
                                ));
                            }
                            choices
                        },
                        theme,
                    )
                    .into_any_element(),
                    row(
                        crate::i18n::t("Zoom"),
                        Some(crate::i18n::t("La grandezza di tutta la libreria. Anche con Ctrl + e Ctrl −, o Ctrl e la rotella del mouse; Ctrl 0 la riporta al 100 %.")),
                        {
                            let mut choices = segments(theme);
                            for (id, label, step) in [
                                ("zoom-out", "−".to_owned(), -1i32),
                                (
                                    "zoom-reset",
                                    if (value.zoom - 1.0).abs() < 0.01 {
                                        crate::i18n::t("100 % (predefinito)").to_string()
                                    } else {
                                        format!("{} %", (value.zoom * 100.0).round())
                                    },
                                    0,
                                ),
                                ("zoom-in", "+".to_owned(), 1),
                            ] {
                                choices = choices.child(
                                    segment(id, label, step == 0 && (value.zoom - 1.0).abs() < 0.01, theme)
                                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                            crate::actions::zoom_by(step, cx)
                                        })),
                                );
                            }
                            choices
                        },
                        theme,
                    )
                    .into_any_element(),
                    row(
                        crate::i18n::t("Colore della copertina sul player"),
                        Some(crate::i18n::t("Anche la barra del player in basso prende i colori della canzone. Si può tenere anche con il colore dietro la libreria spento.")),
                        switch(value.bar_colour, theme)
                            .id("bar-colour")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.change(cx, |v| v.bar_colour = !v.bar_colour)
                            })),
                        theme,
                    )
                    .into_any_element(),
                    self.fade_colour(value, theme, cx),
                    row(
                        crate::i18n::t("Modalità prestazioni"),
                        Some(crate::i18n::t("Per i computer lenti o senza scheda grafica: niente sfumature, ombre e scorrimento morbido. Le scelte qui sopra restano salvate.")),
                        switch(value.performance, theme)
                            .id("performance")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.change(cx, |v| v.performance = !v.performance)
                            })),
                        theme,
                    )
                    .into_any_element(),
                ],
            ))
            .child(self.themes_block(value, theme, cx))
            // The mini player is the strip; the square and the others are skins.
            .child(self.skins_block(value, theme, cx))
            .child(group(
                "",
                theme,
                vec![
                    row(
                        crate::i18n::t("Sempre in primo piano"),
                        Some(crate::i18n::t("Il mini player resta sopra le altre finestre. Anche con la puntina sul player o il tasto T. La dimensione si sceglie col tasto destro sul mini player.")),
                        switch(on_top, theme).id("on-top").on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.change(cx, |v| v.always_on_top = !v.always_on_top)
                            },
                        )),
                        theme,
                    )
                    .into_any_element(),
                ],
            ))
            .into_any_element()
    }
}

impl SettingsPage {
    /// The language in use; a click opens the list of the others under it.
    fn language_menu(&self, now: &str, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        const WIDTH: f32 = 170.;
        let (open, up) = (self.language_open, self.language_up);
        let choices: Vec<(&'static str, &'static str)> =
            std::iter::once(("", crate::i18n::t("Sistema")))
                .chain(crate::i18n::Language::ALL.map(|l| (l.code(), l.name())))
                .collect();
        let name = choices
            .iter()
            .find(|(code, _)| *code == now)
            .map_or(choices[0].1, |(_, name)| *name);
        div()
            .relative()
            .child(
                div()
                    .id("language")
                    .w(px(WIDTH))
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.hairline)
                    .bg(theme.segment)
                    .cursor_pointer()
                    .hover(|d| d.bg(theme.hover))
                    .child(name)
                    .child(icon("chevron-down", 12., theme.muted))
                    // Open, a press here is one outside the list, which closes it.
                    .when(!open, |d| {
                        d.on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            let room = window.viewport_size().height - event.position().y;
                            let height = 260. * crate::zoom::factor(window);
                            this.language_up = f32::from(room) < height;
                            this.language_open = true;
                            cx.notify();
                        }))
                    }),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(if up { -4. } else { 36. }))
                        .left_0()
                        .child(gpui::deferred(
                            gpui::anchored()
                                .anchor(if up {
                                    gpui::Corner::BottomLeft
                                } else {
                                    gpui::Corner::TopLeft
                                })
                                .snap_to_window_with_margin(gpui::px(8.))
                                .child(
                                    div()
                                        .w(px(WIDTH))
                                        .p(px(4.))
                                        .occlude()
                                        .flex()
                                        .flex_col()
                                        .rounded(px(10.))
                                        .border_1()
                                        .border_color(theme.hairline_strong)
                                        .bg(theme.raised)
                                        .shadow_lg()
                                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                            this.language_open = false;
                                            cx.notify();
                                        }))
                                        .children(choices.into_iter().map(|(code, name)| {
                                            div()
                                                .id(SharedString::from(format!("language-{code}")))
                                                .h(px(30.))
                                                .px(px(8.))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .rounded(px(6.))
                                                .cursor_pointer()
                                                .hover(|d| d.bg(theme.hover))
                                                .child(name)
                                                .when(code == now, |d| {
                                                    d.child(icon("check", 13., theme.accent_text))
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _: &ClickEvent, _, cx| {
                                                        this.language_open = false;
                                                        this.change(cx, |v| {
                                                            v.language = code.to_owned()
                                                        })
                                                    },
                                                ))
                                        })),
                                ),
                        )),
                )
            })
            .into_any_element()
    }
}

impl SettingsPage {
    /// Skins: LumiFi's own player first (always there), then the installed skins, the ways to
    /// add one and creator mode.
    fn skins_block(&self, value: &Settings, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let active = crate::skin::active(cx).read(cx);
        let error = active.error.clone();
        let creator = value.skin_folder.clone();
        let chosen = if creator.is_some() {
            String::new()
        } else {
            value.skin.clone()
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        rows.push(
            row(
                crate::i18n::t("Striscia"),
                Some(crate::i18n::t("Il mini player di LumiFi, senza skin.")),
                div()
                    .id("skin-none")
                    .cursor_pointer()
                    .child(radio(chosen.is_empty() && creator.is_none(), theme))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.choose_skin(String::new(), cx)
                    })),
                theme,
            )
            .into_any_element(),
        );
        for (folder, read) in &self.skins {
            let selected = *folder == chosen;
            let pick = folder.clone();
            let drop = folder.clone();
            let preview = self
                .skins
                .get(folder)
                .and_then(|r| r.as_ref().ok())
                .map(|s| s.folder.join("preview.png"))
                .filter(|p| p.is_file());
            let (title, hint): (SharedString, SharedString) = match read {
                Ok(skin) => (
                    skin.name.clone().into(),
                    [
                        (!skin.author.is_empty()).then(|| format!("di {}", skin.author)),
                        (!skin.version.is_empty()).then(|| {
                            crate::tr!(
                                "versione {}",
                                "version {}",
                                "versão {}",
                                "version {}",
                                "Version {}",
                                "versión {}",
                                skin.version
                            )
                        }),
                        Some(format!("{}×{}", skin.width, skin.height)),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ")
                    .into(),
                ),
                Err(e) => (
                    folder.clone().into(),
                    crate::tr!(
                        "Non si può usare: {e}",
                        "Can't be used: {e}",
                        "Não pode ser usado: {e}",
                        "Inutilisable : {e}",
                        "Nicht verwendbar: {e}",
                        "No se puede usar: {e}"
                    )
                    .into(),
                ),
            };
            let usable = read.is_ok();
            rows.push(
                div()
                    .w_full()
                    .px(px(18.))
                    .py(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .w(px(84.))
                            .h(px(48.))
                            .flex_none()
                            .rounded(px(6.))
                            .overflow_hidden()
                            .bg(theme.ground)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(match preview {
                                Some(path) => gpui::img(path)
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Contain)
                                    .into_any_element(),
                                None => icon("waves", 18., theme.faint).into_any_element(),
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(if usable {
                                        theme.muted
                                    } else {
                                        theme.accent_text
                                    })
                                    .child(hint),
                            ),
                    )
                    .when(usable, |d| {
                        let edit = crate::skin::skins_dir().join(folder);
                        d.child(
                            div()
                                .id(SharedString::from(format!("skin-edit-{folder}")))
                                .text_size(px(12.))
                                .text_color(theme.muted)
                                .cursor_pointer()
                                .hover(|d| d.text_color(theme.accent_text))
                                .child(crate::i18n::t("Modifica"))
                                .on_click(move |_, _, cx| {
                                    let edit = edit.clone();
                                    cx.defer(move |cx| crate::windows::open_skin_editor(edit, cx))
                                }),
                        )
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("skin-remove-{folder}")))
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .cursor_pointer()
                            .hover(|d| d.text_color(theme.accent_text))
                            .child(crate::i18n::t("Rimuovi"))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                crate::skin::remove(&drop);
                                this.skins = crate::skin::installed();
                                if this.settings.read(cx).value.skin == drop {
                                    this.choose_skin(String::new(), cx);
                                }
                                cx.notify();
                            })),
                    )
                    .when(usable, |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("skin-pick-{folder}")))
                                .cursor_pointer()
                                .child(radio(selected, theme))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.choose_skin(pick.clone(), cx)
                                })),
                        )
                    })
                    .into_any_element(),
            );
        }
        rows.push(
            div()
                .w_full()
                .px(px(18.))
                .py(px(12.))
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    outline_button("skin-new", crate::i18n::t("Crea nuova skin"), theme)
                        .bg(theme.accent)
                        .border_color(theme.accent)
                        .text_color(theme.on_accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            match crate::skin_doc::create_skin(crate::i18n::t("Nuova skin")) {
                                Ok(folder) => {
                                    this.skin_problem = None;
                                    cx.defer(move |cx| {
                                        crate::windows::open_skin_editor(folder, cx)
                                    });
                                }
                                Err(e) => {
                                    this.skin_problem = Some(
                                        crate::tr!(
                                            "Non riesco a creare la skin: {e}",
                                            "Can't create the skin: {e}",
                                            "Não foi possível criar a skin: {e}",
                                            "Impossible de créer la skin : {e}",
                                            "Die Skin lässt sich nicht erstellen: {e}",
                                            "No se puede crear la skin: {e}"
                                        )
                                        .into(),
                                    );
                                }
                            }
                            cx.notify();
                        })),
                )
                .child(
                    outline_button("skin-install", crate::i18n::t("Installa skin…"), theme)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.install_skin(cx))),
                )
                .child(
                    outline_button(
                        "skin-example",
                        crate::i18n::t("Aggiungi la skin d'esempio"),
                        theme,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        match crate::skin::install_example() {
                            Ok(_) => this.skin_problem = None,
                            Err(e) => this.skin_problem = Some(e.0.into()),
                        }
                        this.skins = crate::skin::installed();
                        cx.notify();
                    })),
                )
                .child(
                    outline_button(
                        "skin-folder",
                        crate::i18n::t("Apri la cartella delle skin"),
                        theme,
                    )
                    .on_click(|_, _, cx| {
                        let dir = crate::skin::skins_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        cx.open_with_system(&dir);
                    }),
                )
                .into_any_element(),
        );
        let creator_row = match &creator {
            None => row(
                crate::i18n::t("Modalità creatore"),
                Some(crate::i18n::t(
                    "Per chi scrive la skin a mano: LumiFi la legge da una cartella e la ricarica a ogni salvataggio. Per farla col mouse c'è \"Crea nuova skin\" (l'editor).",
                )),
                outline_button("skin-creator", crate::i18n::t("Scegli cartella…"), theme)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.creator_folder(cx))),
                theme,
            ),
            Some(folder) => {
                let edit = folder.clone();
                row(
                    SharedString::from(crate::tr!(
                        "Modalità creatore: {}",
                        "Creator mode: {}",
                        "Modo criador: {}",
                        "Mode créateur : {}",
                        "Ersteller-Modus: {}",
                        "Modo creador: {}",
                        folder.display()
                    )),
                    Some(crate::i18n::t("La skin si ricarica da sola quando salvi.")),
                    div()
                        .flex()
                        .gap(px(8.))
                        .when(folder.join("skin.json").is_file(), |d| {
                            d.child(
                                outline_button(
                                    "skin-creator-edit",
                                    crate::i18n::t("Apri nell'editor"),
                                    theme,
                                )
                                .on_click(move |_, _, cx| {
                                    let edit = edit.clone();
                                    cx.defer(move |cx| crate::windows::open_skin_editor(edit, cx))
                                }),
                            )
                        })
                        .child(
                            outline_button("skin-creator-off", crate::i18n::t("Esci"), theme)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.change(cx, |v| v.skin_folder = None)
                                })),
                        ),
                    theme,
                )
            }
        };
        rows.push(creator_row.into_any_element());
        let problem = self
            .skin_problem
            .clone()
            .or_else(|| error.filter(|_| creator.is_some() || !value.skin.is_empty()));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(group(crate::i18n::t("Skin del mini player"), theme, rows))
            .children(problem.map(|p| {
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(10.))
                    .bg(theme.accent_soft)
                    .text_color(theme.accent_text)
                    .text_size(px(12.5))
                    .child(p)
            }))
            .child(
                div()
                    .px(px(4.))
                    .text_size(px(12.))
                    .text_color(theme.faint)
                    .child(crate::i18n::t("Una skin si installa anche trascinando il file .lumiskin su LumiFi. Se una skin non si carica, torna il mini player di LumiFi.")),
            )
            .into_any_element()
    }
}

/// The Spotify account: sign in, the account in use, sync and sign out.
fn spotify_card(theme: &Theme, cx: &mut Context<SettingsPage>) -> AnyElement {
    use crate::spotify::{Status, spotify};
    let model = spotify(cx);
    let (status, syncing, user) = {
        let s = model.read(cx);
        (s.status.clone(), s.syncing, s.user_name())
    };
    let counts = crate::spotify::catalog()
        .read()
        .map(|c| (c.liked.len(), c.playlists.len()))
        .unwrap_or((0, 0));
    let line: SharedString = match &status {
        Status::SignedOut => crate::i18n::t(
            "Le tue playlist e i brani che ti piacciono, suonati da LumiFi. Serve Spotify Premium.",
        )
        .into(),
        Status::SigningIn => crate::spotify::core::phase().into(),
        Status::Connecting => crate::i18n::t("Collegamento a Spotify…").into(),
        Status::SignedIn => crate::tr!(
            "Collegato come {} · {} brani che ti piacciono · {} playlist{}",
            "Signed in as {} · {} liked songs · {} playlists{}",
            "Conectado como {} · {} músicas curtidas · {} playlists{}",
            "Connecté en tant que {} · {} titres likés · {} playlists{}",
            "Angemeldet als {} · {} Lieblingssongs · {} Playlists{}",
            "Conectado como {} · {} canciones que te gustan · {} playlists{}",
            user.unwrap_or_else(|| "te".into()),
            crate::library_window::parts::thousands(counts.0),
            counts.1,
            if syncing {
                crate::i18n::t(" · aggiornamento…")
            } else {
                ""
            }
        )
        .into(),
        Status::Failed(error) => crate::tr!(
            "Non collegato: {error}",
            "Not connected: {error}",
            "Não conectado: {error}",
            "Non connecté : {error}",
            "Nicht verbunden: {error}",
            "No conectado: {error}"
        )
        .into(),
    };
    let buttons = div().flex().gap(px(8.)).flex_none();
    let buttons = match status {
        Status::SignedIn => buttons
            .child(
                outline_button("sp-sync", crate::i18n::t("Aggiorna"), theme).on_click(cx.listener(
                    |_, _: &ClickEvent, _, cx| spotify(cx).update(cx, |s, cx| s.sync(cx)),
                )),
            )
            .child(
                outline_button("sp-out", crate::i18n::t("Esci"), theme).on_click(cx.listener(
                    |_, _: &ClickEvent, _, cx| spotify(cx).update(cx, |s, cx| s.sign_out(cx)),
                )),
            ),
        Status::SigningIn => buttons
            .child(
                outline_button("sp-log2", crate::i18n::t("Registro"), theme)
                    .on_click(|_, _, cx: &mut App| cx.open_with_system(&crate::logfile::path())),
            )
            .child(
                outline_button("sp-cancel", crate::i18n::t("Annulla"), theme).on_click(
                    cx.listener(|_, _: &ClickEvent, _, cx| {
                        spotify(cx).update(cx, |s, cx| s.cancel_sign_in(cx))
                    }),
                ),
            ),
        Status::Connecting => buttons,
        Status::SignedOut | Status::Failed(_) => buttons
            .map(|d| {
                d.child(
                    outline_button("sp-log", crate::i18n::t("Registro"), theme).on_click(
                        |_, _, cx: &mut App| cx.open_with_system(&crate::logfile::path()),
                    ),
                )
            })
            .child(
                outline_button("sp-in", crate::i18n::t("Accedi con Spotify"), theme)
                    .bg(theme.accent)
                    .text_color(theme.on_accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        spotify(cx).update(cx, |s, cx| s.sign_in(cx))
                    })),
            ),
    };
    div()
        .px(px(18.))
        .py(px(12.))
        .flex()
        .items_center()
        .gap(px(14.))
        .child(
            div()
                .size(px(36.))
                .flex_none()
                .rounded(px(9.))
                .bg(theme.accent_soft)
                .flex()
                .items_center()
                .justify_center()
                .child(icon("note", 17., theme.accent_text)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::i18n::t("Spotify")),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .line_height(px(17.))
                        .child(line),
                ),
        )
        .child(buttons)
        .into_any_element()
}

/// Soloist, for the accounts that can't play inside LumiFi (see `spotify::soloist`).
fn soloist_row(theme: &Theme, cx: &mut Context<SettingsPage>) -> Option<AnyElement> {
    use crate::spotify::soloist::{self, Phase};
    use crate::spotify::spotify;
    if !soloist::supported() || !spotify(cx).read(cx).signed_in() {
        return None;
    }
    let refused = soloist::refused();
    let ready = soloist::takes_over();
    let line = if !refused {
        crate::i18n::t(
            "Non ti serve: il tuo account suona dentro LumiFi. È il piano B se un giorno Spotify lo blocca.",
        )
    } else if !ready {
        crate::i18n::t(
            "Spotify non lascia suonare il tuo account dentro LumiFi. Con Soloist, il suo lettore ufficiale, funziona: ti guido io, 3 minuti.",
        )
    } else {
        match soloist::phase() {
            Phase::Linked => {
                crate::i18n::t("Acceso: i brani Spotify suonano su questo computer con Soloist.")
            }
            Phase::Downloading(_) => crate::i18n::t("Lo sto aggiornando…"),
            Phase::Failed(_) => crate::i18n::t("Non parte. Apri la guida per vedere perché."),
            Phase::Waiting => crate::i18n::t("Va scelto di nuovo nell'app Spotify: apri la guida."),
            Phase::Off | Phase::Starting => crate::i18n::t("Lo sto accendendo…"),
        }
    };
    let open = outline_button(
        "soloist-guide",
        if refused && !ready {
            crate::i18n::t("Sistemiamolo")
        } else {
            crate::i18n::t("Guida")
        },
        theme,
    )
    .when(refused && !ready, |b| {
        b.bg(theme.accent)
            .text_color(theme.on_accent)
            .font_weight(FontWeight::SEMIBOLD)
    })
    .on_click(|_, _, cx: &mut App| spotify(cx).update(cx, |s, cx| s.open_guide(cx)));
    Some(
        div()
            .px(px(18.))
            .py(px(12.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(
                div()
                    .size(px(36.))
                    .flex_none()
                    .rounded(px(9.))
                    .bg(theme.field)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("speaker", 17., theme.muted)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Soloist"))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .line_height(px(17.))
                            .child(line),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .when(soloist::has_key(), |d| {
                        d.child(
                            outline_button("soloist-remove", crate::i18n::t("Rimuovi"), theme)
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                    soloist::forget(true);
                                    cx.notify();
                                })),
                        )
                    })
                    .child(open),
            )
            .into_any_element(),
    )
}

fn services(theme: &Theme, cx: &mut Context<SettingsPage>) -> AnyElement {
    let spotify = spotify_card(theme, cx);
    let list = [
        (
            crate::i18n::t("Apple Music"),
            crate::i18n::t("Comanda Music.app: playlist, play, pausa e salto. Solo su Mac."),
        ),
        (
            crate::i18n::t("Last.fm"),
            crate::i18n::t("Registra ogni brano che ascolti sul tuo profilo."),
        ),
        (
            crate::i18n::t("YouTube Music"),
            crate::i18n::t("Allo studio."),
        ),
    ];
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(title(crate::i18n::t("Servizi")))
                .child(div().text_color(theme.muted).child(
                crate::i18n::t("Spotify è la parte principale di LumiFi; gli altri servizi arrivano più avanti."),
            )),
        )
        .child(group(
            "",
            theme,
            [Some(spotify), soloist_row(theme, cx)]
                .into_iter()
                .flatten()
                .collect(),
        ))
        .child(group(
            "",
            theme,
            list.iter()
                .map(|(name, hint)| {
                    div()
                        .px(px(18.))
                        .py(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .child(
                            div()
                                .size(px(36.))
                                .flex_none()
                                .rounded(px(9.))
                                .bg(theme.field)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon("note", 17., theme.muted)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(*name))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted)
                                        .child(*hint),
                                ),
                        )
                        .child(badge(crate::i18n::t("In arrivo"), theme))
                        .into_any_element()
                })
                .collect(),
        ))
        .into_any_element()
}

fn about(theme: &Theme, cx: &mut Context<SettingsPage>) -> AnyElement {
    let version = crate::updates::current_label();
    let link = |id: &'static str, label: &'static str, url: &'static str| {
        div()
            .id(id)
            .text_color(theme.accent_text)
            .cursor_pointer()
            .hover(|d| d.underline())
            .child(label)
            .on_click(move |_, _, cx: &mut App| cx.open_url(url))
    };
    let _ = cx;
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(title(crate::i18n::t("Informazioni")))
        .child(
            div()
                .rounded(px(12.))
                .border_1()
                .border_color(theme.hairline)
                .bg(theme.surface)
                .px(px(24.))
                .py(px(32.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.))
                .child(logo(56., theme))
                .child(
                    div()
                        .px(px(18.))
                        .py(px(5.))
                        .rounded_full()
                        .border_1()
                        .border_color(theme.hairline)
                        .bg(theme.field)
                        .text_size(px(15.))
                        .font_weight(FontWeight::BOLD)
                        .child(version.clone()),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .child(crate::i18n::t("Fatto da"))
                        .child(link("author", "hydese", AUTHOR))
                        .child("·")
                        .child(link("handle", "@hydesee", "https://x.com/hydesee")),
                )
                .child(
                    div()
                        .max_w(px(400.))
                        .text_color(theme.muted)
                        .text_center()
                        .line_height(px(20.))
                        .child(crate::i18n::t("Un music player piccolo e leggero, con audio lossless in alta qualità.")),
                )
                .child(
                    outline_button("whats-new", crate::i18n::t("Mostra le novità di questa versione"), theme)
                        .mt(px(6.))
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::whatsnew::ShowWhatsNew), cx)
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(version)
                .child("·")
                .child(link("github", crate::i18n::t("GitHub"), REPOSITORY))
                .child("·")
                .child(link("notes", crate::i18n::t("Note di rilascio"), RELEASES))
                .child(crate::i18n::t("· GNU GPL v3 o successiva")),
        )
        .into_any_element()
}
