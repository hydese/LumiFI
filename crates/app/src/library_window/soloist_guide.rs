//! The guide to Soloist (see `spotify::soloist`): why this account needs it, the key to get from
//! Spotify's page, the download, the device to pick in the Spotify app. It follows what really
//! happens: each step ticks itself and the last one closes it.

use crate::zoom::px;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement,
    SharedString, Styled, div, prelude::*, relative,
};

use super::LibraryWindow;
use super::overlays::{button, modal_backdrop};
use crate::spotify::soloist::{self, Phase, Problem};
use crate::spotify::{GuideStep, spotify};
use crate::text_input::{InputEvent, TextInput};
use crate::theme::Theme;
use crate::widgets::icon;

/// What the guide keeps while it is open.
pub(super) struct Guide {
    field: Entity<TextInput>,
    /// How long the field's text was: a key arrives all at once.
    field_len: usize,
    /// The key pasted, not used yet. Shown only by its ends.
    key: Option<String>,
    /// What was pasted can't be a key.
    wrong: bool,
    /// "Non compare?" is open.
    help: bool,
}

impl Guide {
    pub fn new(cx: &mut Context<LibraryWindow>) -> Self {
        Self {
            field: cx.new(|cx| TextInput::new(crate::i18n::t("Incolla qui la chiave"), cx)),
            field_len: 0,
            key: None,
            wrong: false,
            help: false,
        }
    }

    pub fn field(&self) -> &Entity<TextInput> {
        &self.field
    }
}

/// "AbCd••••••wxYZ".
fn masked(key: &str) -> String {
    let ends: Vec<char> = key.chars().collect();
    let first: String = ends.iter().take(4).collect();
    let last: String = ends[ends.len().saturating_sub(4)..].iter().collect();
    format!("{first}••••••••••{last}")
}

impl LibraryWindow {
    pub(super) fn on_guide_field(
        &mut self,
        field: Entity<TextInput>,
        event: &InputEvent,
        cx: &mut Context<Self>,
    ) {
        let text = field.read(cx).text().to_owned();
        match event {
            InputEvent::Changed => {
                let pasted = text.len() >= self.guide.field_len + 16;
                self.guide.field_len = text.len();
                self.guide.wrong = false;
                if pasted {
                    self.take_key(&text, cx);
                }
            }
            InputEvent::Submit => self.take_key(&text, cx),
            _ => {}
        }
        cx.notify();
    }

    fn take_key(&mut self, text: &str, cx: &mut Context<Self>) {
        self.guide.key = soloist::clean_key(text);
        self.guide.wrong = self.guide.key.is_none();
        if self.guide.key.is_some() {
            self.clear_guide_field(cx);
        }
        cx.notify();
    }

    fn clear_guide_field(&mut self, cx: &mut Context<Self>) {
        self.guide.field_len = 0;
        self.guide
            .field
            .clone()
            .update(cx, |f, cx| f.set_text("", cx));
    }

    fn guide_to(&mut self, step: Option<GuideStep>, cx: &mut Context<Self>) {
        self.guide.help = false;
        self.guide.wrong = false;
        if step != Some(GuideStep::Key) {
            self.guide.key = None;
            self.clear_guide_field(cx);
        }
        // Nobody needs it running for an account that plays here.
        if step.is_none() && !soloist::refused() {
            soloist::stop();
        }
        spotify(cx).update(cx, |s, cx| s.set_guide(step, cx));
    }

    pub(super) fn render_guide(
        &mut self,
        step: GuideStep,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let number = step as usize;
        let dots = (0..4).map(|i| {
            div()
                .w(px(if i == number { 20. } else { 6. }))
                .h(px(6.))
                .rounded(px(3.))
                .bg(if i <= number {
                    theme.accent
                } else {
                    theme.switch_off
                })
        });
        let body = match step {
            GuideStep::Why => self.guide_why(theme),
            GuideStep::Key => self.guide_key(theme, cx),
            GuideStep::Link => self.guide_link(theme, cx),
            GuideStep::Done => self.guide_done(theme),
        };
        let back = match step {
            GuideStep::Key => Some(GuideStep::Why),
            GuideStep::Link => Some(GuideStep::Key),
            _ => None,
        };
        let next: Option<AnyElement> = match step {
            GuideStep::Why => Some(
                button("g-start", crate::i18n::t("Cominciamo"), true, theme)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.guide_to(Some(GuideStep::Key), cx)
                    }))
                    .into_any_element(),
            ),
            GuideStep::Key => {
                let ready = self.guide.key.is_some();
                Some(
                    button(
                        "g-download",
                        crate::i18n::t("Scarica Soloist e continua"),
                        true,
                        theme,
                    )
                    .when(!ready, |b| b.opacity(0.4).cursor_default())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if let Some(key) = this.guide.key.take() {
                            soloist::use_key(key);
                            this.guide_to(Some(GuideStep::Link), cx);
                        }
                    }))
                    .into_any_element(),
                )
            }
            GuideStep::Link => None,
            GuideStep::Done => Some(
                button("g-done", crate::i18n::t("Inizia ad ascoltare"), true, theme)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.guide_to(None, cx)))
                    .into_any_element(),
            ),
        };
        modal_backdrop(theme)
            .child(
                div()
                    .id("guide")
                    .occlude()
                    .relative()
                    .w(px(560.))
                    .h(px(560.))
                    .max_h(relative(0.96))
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
                            .id("g-close")
                            .absolute()
                            .top(px(16.))
                            .right(px(16.))
                            .size(px(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|d| d.bg(theme.hover))
                            .child(icon("close", 13., theme.muted))
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.guide_to(None, cx)),
                            ),
                    )
                    .child(
                        div()
                            .id(("guide-body", number))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .h(px(38.))
                            .items_center()
                            .justify_between()
                            .child(match back {
                                Some(back) => quiet("g-back", crate::i18n::t("Indietro"), theme)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.guide_to(Some(back), cx)
                                    }))
                                    .into_any_element(),
                                None => div().into_any_element(),
                            })
                            .children(next),
                    ),
            )
            .into_any_element()
    }

    fn guide_why(&self, theme: &Theme) -> AnyElement {
        let what = if soloist::refused() {
            crate::i18n::t(
                "Spotify non lascia suonare il tuo account dentro programmi come LumiFi. Succede a sempre più persone, anche con Premium: non hai sbagliato niente e non dipende dal computer.",
            )
        } else {
            crate::i18n::t(
                "Spotify non lascia suonare alcuni account dentro programmi come LumiFi. Il tuo per ora suona: questa guida ti serve solo se un giorno smette.",
            )
        };
        column()
            .child(heading(crate::i18n::t("Facciamo suonare Spotify"), theme))
            .child(text(what, theme))
            .child(text(
                crate::i18n::t("La soluzione è di Spotify stessa: si chiama Soloist, un piccolo lettore senza finestre. LumiFi lo scarica, lo accende e lo spegne da solo; tu continui a usare LumiFi come sempre."),
                theme,
            ))
            .child(
                card(theme)
                    .child(label(crate::i18n::t("Si fa una volta sola, in circa 3 minuti"), theme))
                    .child(numbered(1, crate::i18n::t("Prendi la tua chiave dal sito di Spotify (gratis, con Premium)."), theme))
                    .child(numbered(2, crate::i18n::t("La incolli qui e LumiFi scarica Soloist (10 MB, da Spotify)."), theme))
                    .child(numbered(3, crate::i18n::t("Lo scegli una volta nell'app Spotify, sul telefono o sul computer."), theme)),
            )
            .child(small(
                crate::i18n::t("Con Soloist i brani Spotify non passano dall'equalizzatore e dalla dissolvenza di LumiFi, e non si sentono nei Jam. La musica sul computer resta com'è."),
                theme,
            ))
            .into_any_element()
    }

    fn guide_key(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let entry =
            match &self.guide.key {
                Some(key) => div()
                    .h(px(44.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(10.))
                    .bg(theme.accent_soft)
                    .child(icon("check", 16., theme.accent_text))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(masked(key)),
                    )
                    .child(quiet("g-change", crate::i18n::t("Cambia"), theme).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.guide.key = None;
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
                None => div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(38.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .rounded(px(9.))
                            .bg(theme.field)
                            .child(self.guide.field.clone()),
                    )
                    .child(
                        button("g-paste", crate::i18n::t("Incolla"), false, theme).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                let text = cx
                                    .read_from_clipboard()
                                    .and_then(|c| c.text())
                                    .unwrap_or_default();
                                this.take_key(&text, cx);
                            }),
                        ),
                    )
                    .into_any_element(),
            };
        column()
            .child(heading(crate::i18n::t("La tua chiave"), theme))
            .child(text(
                crate::i18n::t("È una specie di password che dice a Spotify: «questo lettore è mio». La crei tu e vale solo per te."),
                theme,
            ))
            .child(
                card(theme)
                    .child(numbered(1, crate::i18n::t("Apri la pagina di Spotify ed entra con il tuo account Premium. Se chiede di accettare le condizioni, leggile e accettale."), theme))
                    .child(
                        div().pl(px(34.)).flex().child(
                            button("g-open", crate::i18n::t("Apri la pagina di Spotify"), true, theme)
                                .gap(px(8.))
                                .child(icon("external", 14., theme.on_accent))
                                .on_click(|_, _, cx: &mut App| cx.open_url(soloist::KEY_PAGE)),
                        ),
                    )
                    .child(numbered(2, crate::i18n::t("Premi il pulsante che genera la chiave («Generate») e copiala."), theme))
                    .child(numbered(3, crate::i18n::t("Torna qui e incollala:"), theme))
                    .child(div().pl(px(34.)).child(entry)),
            )
            .when(self.guide.wrong, |d| {
                d.child(problem(
                    crate::i18n::t("Questa non sembra una chiave. Torna sulla pagina di Spotify, copiala tutta e riprova."),
                    theme,
                ))
            })
            .child(small(
                crate::i18n::t("La chiave resta su questo computer e va solo a Soloist. Non darla a nessuno e non metterla in uno screenshot."),
                theme,
            ))
            .into_any_element()
    }

    fn guide_link(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let phase = soloist::phase();
        let column = column().child(heading(
            match phase {
                Phase::Waiting | Phase::Linked => crate::i18n::t("Ora sceglilo nell'app Spotify"),
                Phase::Failed(_) => crate::i18n::t("Qualcosa non va"),
                _ => crate::i18n::t("Preparo Soloist"),
            },
            theme,
        ));
        match phase {
            Phase::Failed(what) => self.guide_failed(column, what, theme, cx),
            Phase::Downloading(fraction) => {
                let percent = (fraction.unwrap_or(0.) * 100.).round() as u32;
                column
                    .child(text(
                        crate::tr!(
                            "Lo scarico da Spotify… {percent}%",
                            "Downloading it from Spotify… {percent}%", "Baixando do Spotify… {percent}%", "Téléchargement depuis Spotify… {percent}%", "Wird von Spotify geladen … {percent}%", "Descargándolo de Spotify… {percent}%"
                        ),
                        theme,
                    ))
                    .child(
                        div()
                            .h(px(6.))
                            .w_full()
                            .rounded(px(3.))
                            .bg(theme.switch_off)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(fraction.unwrap_or(0.).max(0.02)))
                                    .rounded(px(3.))
                                    .bg(theme.accent),
                            ),
                    )
                    .into_any_element()
            }
            Phase::Off | Phase::Starting => column
                .child(text(crate::i18n::t("Lo sto accendendo…"), theme))
                .child(small(firewall_hint(), theme))
                .into_any_element(),
            Phase::Linked => column
                .child(text(
                    crate::i18n::t("Collegato! Aspetto che compaia tra i dispositivi del tuo account…"),
                    theme,
                ))
                .child(
                    card(theme)
                        .child(label(crate::i18n::t("Resta fermo qui?"), theme))
                        .child(text(
                            match spotify(cx).read(cx).user_name() {
                                Some(name) => crate::tr!(
                                    "Forse nell'app Spotify c'è un altro account. In LumiFi sei entrato come «{name}»: usa lo stesso nell'app, poi collega di nuovo.",
                                    "The Spotify app may be using another account. In LumiFi you are signed in as “{name}”: use the same one in the app, then link again.", "Talvez o app do Spotify use outra conta. No LumiFi você entrou como “{name}”: use a mesma no app e vincule de novo.", "L'application Spotify utilise peut-être un autre compte. Dans LumiFi, vous êtes connecté en tant que « {name} » : utilisez le même dans l'application, puis associez à nouveau.", "Vielleicht nutzt die Spotify-App ein anderes Konto. In LumiFi bist du als „{name}“ angemeldet: Nimm in der App dasselbe und verbinde neu.", "Quizá la app de Spotify use otra cuenta. En LumiFi has entrado como «{name}»: usa la misma en la app y vincula de nuevo."
                                ),
                                None => crate::i18n::t("Accedi prima a Spotify dentro LumiFi (Impostazioni › Servizi), con lo stesso account dell'app.").to_owned(),
                            },
                            theme,
                        ))
                        .child(div().flex().child(self.link_again(theme, cx))),
                )
                .into_any_element(),
            Phase::Waiting => column
                .child(
                    card(theme)
                        .child(numbered(1, crate::i18n::t("Apri l'app Spotify sul telefono o sul computer, sulla stessa rete Wi-Fi e con lo stesso account."), theme))
                        .child(
                            numbered(2, crate::i18n::t("Fai partire un brano e tocca l'icona dei dispositivi:"), theme)
                                .child(icon("devices", 18., theme.accent_text)),
                        )
                        .child(numbered(3, crate::i18n::t("Nell'elenco scegli questo:"), theme))
                        .child(
                            div().pl(px(34.)).child(
                                div()
                                    .h(px(48.))
                                    .px(px(14.))
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .rounded(px(10.))
                                    .border_2()
                                    .border_color(theme.accent)
                                    .child(icon("speaker", 18., theme.accent_text))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(14.5))
                                            .font_weight(FontWeight::BOLD)
                                            .child(soloist::device_name()),
                                    ),
                            ),
                        ),
                )
                .child(text(
                    crate::i18n::t("Appena lo scegli me ne accorgo e andiamo avanti da soli."),
                    theme,
                ))
                .child(
                    div().flex().child(
                        quiet("g-help", crate::i18n::t("Non compare nell'elenco?"), theme)
                            .px_0()
                            .text_color(theme.accent_text)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.guide.help = !this.guide.help;
                                cx.notify();
                            })),
                    ),
                )
                .when(self.guide.help, |d| {
                    d.child(
                        card(theme)
                            .child(bullet(crate::i18n::t("Telefono e computer devono essere sulla stessa rete: niente dati mobili, niente Wi-Fi «ospiti»."), theme))
                            .child(bullet(crate::i18n::t("Se usi una VPN, spegnila per un minuto."), theme))
                            .child(bullet(firewall_hint(), theme))
                            .child(bullet(crate::i18n::t("Chiudi e riapri l'app Spotify, poi guarda di nuovo l'elenco."), theme))
                            .child(bullet(crate::i18n::t("Lo scegli ma non si collega? Forse la chiave è copiata male: torna indietro e rimettila."), theme))
                            .child(div().flex().child(self.link_again(theme, cx))),
                    )
                })
                .into_any_element(),
        }
    }

    fn link_again(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        button("g-again", crate::i18n::t("Collega di nuovo"), false, theme)
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                soloist::link_again();
                cx.notify();
            }))
            .into_any_element()
    }

    fn guide_failed(
        &self,
        column: gpui::Div,
        what: Problem,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let explained: SharedString = match &what {
            Problem::Download(reason) => crate::tr!(
                "Non riesco a scaricare Soloist da Spotify. Controlla la connessione e riprova. ({reason})",
                "Can't download Soloist from Spotify. Check the connection and try again. ({reason})", "Não foi possível baixar o Soloist do Spotify. Verifique a conexão e tente de novo. ({reason})", "Impossible de télécharger Soloist depuis Spotify. Vérifiez la connexion et réessayez. ({reason})", "Soloist lässt sich nicht von Spotify laden. Prüf die Verbindung und versuch es noch einmal. ({reason})", "No se puede descargar Soloist de Spotify. Comprueba la conexión e inténtalo de nuevo. ({reason})"
            )
            .into(),
            Problem::Key => crate::i18n::t("Spotify non accetta questa chiave. Di solito è copiata a metà, oppure ne hai creata una nuova e questa non vale più.").into(),
            Problem::Stopped => crate::i18n::t("Soloist si chiude subito. Può essere la chiave sbagliata, oppure l'antivirus che lo ferma: se ti ha avvisato, consentilo.").into(),
            Problem::Expired => crate::i18n::t("Questa versione di Soloist è scaduta e Spotify non ne ha ancora pubblicata una nuova. Riprova più tardi.").into(),
        };
        let key_first = what == Problem::Key;
        column
            .child(problem(explained, theme))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        button("g-retry", crate::i18n::t("Riprova"), !key_first, theme).on_click(
                            cx.listener(|_, _: &ClickEvent, _, cx| {
                                soloist::start();
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        button("g-rekey", crate::i18n::t("Cambia chiave"), key_first, theme)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.guide_to(Some(GuideStep::Key), cx)
                            })),
                    )
                    .child(
                        button("g-log", crate::i18n::t("Registro"), false, theme).on_click(
                            |_, _, cx: &mut App| cx.open_with_system(&crate::logfile::path()),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn guide_done(&self, theme: &Theme) -> AnyElement {
        div()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .child(
                div()
                    .size(px(76.))
                    .rounded_full()
                    .bg(theme.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("check", 36., theme.on_accent)),
            )
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .child(crate::i18n::t("Fatto!")),
            )
            .child(
                text(
                    if soloist::refused() {
                        crate::i18n::t("Da adesso premi play in LumiFi e la musica esce da questo computer. Soloist si accende e si aggiorna da solo: non devi più pensarci.")
                    } else {
                        crate::i18n::t("Soloist è pronto. Il tuo account però suona già dentro LumiFi, quindi resta spento finché non serve.")
                    },
                    theme,
                )
                .max_w(px(400.))
                .text_center(),
            )
            .into_any_element()
    }
}

/// The question the system asks the first time Soloist looks at the network.
fn firewall_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        crate::i18n::t("Se il Mac chiede di trovare dispositivi nella rete locale, premi Consenti.")
    } else {
        crate::i18n::t("Se Windows chiede il permesso per «soloist» nella rete, premi Consenti.")
    }
}

fn column() -> gpui::Div {
    div().flex().flex_col().gap(px(14.))
}

fn heading(words: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .text_size(px(22.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme.text)
        .child(words)
}

fn label(words: &'static str, _theme: &Theme) -> gpui::Div {
    div().font_weight(FontWeight::SEMIBOLD).child(words)
}

fn text(words: impl Into<SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .text_size(px(13.5))
        .line_height(px(20.))
        .text_color(theme.muted)
        .child(words.into())
}

fn small(words: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(theme.muted)
        .child(words)
}

fn card(theme: &Theme) -> gpui::Div {
    div()
        .p(px(16.))
        .rounded(px(12.))
        .border_1()
        .border_color(theme.hairline)
        .flex()
        .flex_col()
        .gap(px(12.))
}

fn numbered(number: usize, words: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .size(px(22.))
                .flex_none()
                .rounded_full()
                .bg(theme.accent_soft)
                .text_color(theme.accent_text)
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .flex()
                .items_center()
                .justify_center()
                .child(number.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.5))
                .line_height(px(19.))
                .child(words),
        )
}

fn bullet(words: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .gap(px(8.))
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(theme.muted)
        .child("•")
        .child(div().flex_1().min_w_0().child(words))
}

fn problem(words: impl Into<SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .gap(px(10.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(10.))
        .bg(theme.field)
        .child(div().pt(px(2.)).child(icon("info", 16., theme.accent_text)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .line_height(px(19.))
                .child(words.into()),
        )
}

fn quiet(id: &'static str, words: &'static str, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(|d| d.bg(theme.hover))
        .child(words)
}

#[cfg(test)]
mod tests {
    use super::masked;

    #[test]
    fn only_the_ends_of_a_key_show() {
        assert_eq!(masked("abcdSECRETSECRETwxyz"), "abcd••••••••••wxyz");
    }
}
