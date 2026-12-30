//! The Jam's small panel, over the player bar by its button and only as tall as it needs: start
//! or join a jam, who is in, the shared queue, the host's permissions, and saving the jam as a
//! playlist.

use crate::zoom::px;
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, div, prelude::*,
};

use super::LibraryWindow;
use crate::jam::{self, Status, protocol::Permissions};
use crate::theme::Theme;
use crate::widgets::OneLine as _;
use crate::widgets::{icon, switch};

fn section(text: String, theme: &Theme) -> gpui::Div {
    div()
        .pt(px(16.))
        .pb(px(6.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.faint)
        .child(text)
}

fn button(
    id: &'static str,
    text: String,
    primary: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(34.))
        .px(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(17.))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .when(primary, |d| {
            d.bg(theme.accent)
                .text_color(theme.on_accent)
                .hover(|d| d.opacity(0.9))
        })
        .when(!primary, |d| {
            d.bg(theme.field)
                .text_color(theme.text)
                .hover(|d| d.bg(theme.hover))
        })
        .child(text)
}

impl LibraryWindow {
    pub(super) fn render_jam(
        &self,
        theme: &Theme,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let jam = jam::jam(cx)?;
        let j = jam.read(cx);
        let theme = *theme;
        let message = j
            .error
            .clone()
            .map(|e| (e, theme.accent_text))
            .or_else(|| j.notice.clone().map(|n| (n, theme.muted)));
        let message = message.map(|(text, colour)| {
            div()
                .pt(px(10.))
                .text_size(px(12.5))
                .text_color(colour)
                .child(text)
        });
        let body = match j.status {
            Status::Off | Status::Connecting => {
                let connecting = j.status == Status::Connecting;
                let create = jam.clone();
                let join = jam.clone();
                let field = self.jam_code.clone();
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(theme.muted)
                            .child(crate::tr!(
                                "Ascoltate insieme la stessa musica, ognuno a casa sua con il suo Spotify.",
                                "Listen to the same music together, each at home with their own Spotify.", "Ouçam juntos a mesma música, cada um em casa com o próprio Spotify.", "Écoutez ensemble la même musique, chacun chez soi avec son Spotify.", "Hört zusammen dieselbe Musik, jeder zu Hause mit dem eigenen Spotify.", "Escuchad juntos la misma música, cada uno en su casa con su Spotify."
                            )),
                    )
                    .child(div().h(px(16.)))
                    .child(if connecting {
                        div()
                            .h(px(34.))
                            .flex()
                            .items_center()
                            .text_color(theme.muted)
                            .child(crate::tr!("Collegamento…", "Connecting…", "Conectando…", "Connexion…", "Verbindung …", "Conectando…"))
                            .into_any_element()
                    } else {
                        button(
                            "jam-create",
                            crate::tr!("Crea una Jam", "Start a jam", "Criar uma Jam", "Créer une Jam", "Jam starten", "Crear una Jam"),
                            true,
                            &theme,
                        )
                        .on_click(move |_, _, cx| create.update(cx, |j, cx| j.create(cx)))
                        .into_any_element()
                    })
                    .child(section(
                        crate::tr!("OPPURE ENTRA CON UN CODICE", "OR JOIN WITH A CODE", "OU ENTRE COM UM CÓDIGO", "OU ENTREZ AVEC UN CODE", "ODER MIT EINEM CODE BEITRETEN", "O ENTRA CON UN CÓDIGO"),
                        &theme,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(34.))
                                    .px(px(12.))
                                    .flex()
                                    .items_center()
                                    .rounded(px(10.))
                                    .bg(theme.field)
                                    .child(self.jam_code.clone()),
                            )
                            .child(
                                button("jam-join", crate::tr!("Entra", "Join", "Entrar", "Entrer", "Beitreten", "Entrar"), false, &theme)
                                    .on_click(move |_, _, cx| {
                                        let code = field.read(cx).text().to_owned();
                                        join.update(cx, |j, cx| j.join(&code, cx));
                                    }),
                            ),
                    )
                    .children(message)
                    .into_any_element()
            }
            Status::On => self.render_jam_on(&jam, message, &theme, cx),
        };
        // Beside the queue when it is open, never over it.
        let right = 14.
            + if self.queue_open {
                self.queue_width(cx) + 14.
            } else {
                0.
            };
        let bottom = super::PLAYER_BAR_HEIGHT + 12. + 10.;
        let height = f32::from(window.viewport_size().height) / crate::zoom::factor(window);
        Some(
            div()
                .absolute()
                .right(px(right))
                .bottom(px(bottom))
                .w(px(330.))
                .occlude()
                .flex()
                .flex_col()
                .rounded(px(20.))
                .bg(theme.raised)
                .border_1()
                .border_color(theme.hairline)
                .shadow(crate::widgets::shadows(vec![gpui::BoxShadow {
                    color: gpui::hsla(0., 0., 0., if theme.dark { 0.5 } else { 0.18 }),
                    offset: gpui::point(gpui::px(0.), gpui::px(10.)),
                    blur_radius: gpui::px(34.),
                    spread_radius: gpui::px(0.),
                }]))
                .child(
                    div()
                        .flex_none()
                        .pl(px(18.))
                        .pr(px(10.))
                        .pt(px(12.))
                        .pb(px(4.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_family(crate::theme::title_font())
                                .text_size(px(19.))
                                .font_weight(FontWeight::BOLD)
                                .child("Jam"),
                        )
                        .child(
                            super::queue_list::head_button("jam-close", "close", 13., &theme)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.jam_open = false;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .id("jam-panel")
                        .max_h(px((height - bottom - 130.).max(160.)))
                        .overflow_y_scroll()
                        .track_scroll(&crate::library_window::autoscroll::keyed("jam-panel"))
                        .px(px(18.))
                        .pb(px(18.))
                        .child(body),
                )
                .into_any_element(),
        )
    }

    fn render_jam_on(
        &self,
        jam: &gpui::Entity<jam::Jam>,
        message: Option<gpui::Div>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let j = jam.read(cx);
        let Some(state) = j.state.clone() else {
            return div().into_any_element();
        };
        let theme = *theme;
        let you = j.you.clone().unwrap_or_default();
        let host = j.is_host();
        let can_skip = j.can_skip();
        let can_pause = j.can_pause();
        let permissions = j.permissions();
        let name_of = |id: &str| {
            state
                .member(id)
                // The first name is enough, and fits.
                .map(|m| {
                    m.name
                        .split_whitespace()
                        .next()
                        .unwrap_or(&m.name)
                        .to_owned()
                })
                .unwrap_or_else(|| {
                    crate::tr!(
                        "chi è uscito",
                        "someone who left",
                        "alguém que saiu",
                        "quelqu'un qui est parti",
                        "jemand, der gegangen ist",
                        "alguien que salió"
                    )
                })
        };
        let code = state.code.clone();

        // The code, big, and the link to pass on.
        let copy_code = code.clone();
        let leave = jam.clone();
        let head = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.faint)
                            .child(crate::tr!(
                                "CODICE DELLA JAM",
                                "JAM CODE",
                                "CÓDIGO DA JAM",
                                "CODE DE LA JAM",
                                "JAM-CODE",
                                "CÓDIGO DE LA JAM"
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text)
                            .child(
                                code.chars()
                                    .map(|c| format!("{c} "))
                                    .collect::<String>()
                                    .trim_end()
                                    .to_owned(),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        button(
                            "jam-copy",
                            crate::tr!(
                                "Copia link",
                                "Copy link",
                                "Copiar link",
                                "Copier le lien",
                                "Link kopieren",
                                "Copiar enlace"
                            ),
                            false,
                            &theme,
                        )
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(jam::link(&copy_code)))
                        }),
                    )
                    .child(
                        button(
                            "jam-leave",
                            crate::tr!("Esci", "Leave", "Sair", "Quitter", "Verlassen", "Salir"),
                            false,
                            &theme,
                        )
                        .on_click(move |_, _, cx| leave.update(cx, |j, cx| j.leave(cx))),
                    ),
            );

        // Who is in.
        let members = div()
            .flex()
            .flex_col()
            .child(section(
                crate::tr!(
                    "PERSONE · {}",
                    "PEOPLE · {}",
                    "PESSOAS · {}",
                    "PERSONNES · {}",
                    "PERSONEN · {}",
                    "PERSONAS · {}",
                    state.members.len()
                ),
                &theme,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(state.members.iter().map(|m| {
                        let initial: String = m
                            .name
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().collect())
                            .unwrap_or_default();
                        let is_host = state.host.as_deref() == Some(m.id.as_str());
                        div()
                            .h(px(32.))
                            .max_w_full()
                            .pl(px(4.))
                            .pr(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded_full()
                            .bg(theme.field)
                            // Whoever started it has the accent.
                            .child(
                                div()
                                    .size(px(24.))
                                    .flex_none()
                                    .rounded_full()
                                    .bg(if is_host {
                                        theme.accent
                                    } else {
                                        theme.accent_soft
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if is_host {
                                        theme.on_accent
                                    } else {
                                        theme.accent_text
                                    })
                                    .child(initial),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(theme.text)
                                    .child(if m.id == you {
                                        crate::tr!(
                                            "{} (tu)",
                                            "{} (you)",
                                            "{} (você)",
                                            "{} (vous)",
                                            "{} (du)",
                                            "{} (tú)",
                                            m.name
                                        )
                                    } else {
                                        m.name.clone()
                                    }),
                            )
                    })),
            );

        // What plays for everyone.
        let now = state.playing.clone().map(|p| {
            let toggle = jam.clone();
            let skip = jam.clone();
            div()
                .flex()
                .flex_col()
                .child(section(
                    if p.paused {
                        crate::tr!(
                            "IN PAUSA", "PAUSED", "EM PAUSA", "EN PAUSE", "PAUSIERT", "EN PAUSA"
                        )
                    } else {
                        crate::tr!(
                            "ORA PER TUTTI",
                            "NOW, FOR EVERYONE",
                            "AGORA PARA TODOS",
                            "EN COURS, POUR TOUS",
                            "JETZT FÜR ALLE",
                            "AHORA PARA TODOS"
                        )
                    },
                    &theme,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .one_line()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text)
                                        .child(p.track.title.clone()),
                                )
                                .child(
                                    div()
                                        .one_line()
                                        .text_size(px(12.))
                                        .text_color(theme.muted)
                                        .child(crate::tr!(
                                            "{} · da {}",
                                            "{} · from {}",
                                            "{} · de {}",
                                            "{} · de {}",
                                            "{} · von {}",
                                            "{} · de {}",
                                            p.track.artists.join(", "),
                                            name_of(&p.by)
                                        )),
                                ),
                        )
                        .when(can_pause, |d| {
                            d.child(
                                div()
                                    .id("jam-toggle")
                                    .size(px(32.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(theme.hover))
                                    .child(icon(
                                        if p.paused { "play" } else { "pause" },
                                        14.,
                                        theme.text,
                                    ))
                                    .on_click(move |_, _, cx| {
                                        toggle.update(cx, |j, cx| j.toggle_play(cx))
                                    }),
                            )
                        })
                        .when(can_skip, |d| {
                            d.child(
                                div()
                                    .id("jam-skip")
                                    .size(px(32.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(theme.hover))
                                    .child(icon("next", 14., theme.text))
                                    .on_click(move |_, _, cx| skip.update(cx, |j, cx| j.skip(cx))),
                            )
                        }),
                )
        });

        // The shared queue.
        let queue = div()
            .flex()
            .flex_col()
            .child(section(
                crate::tr!("IN CODA · {}", "UP NEXT · {}", "NA FILA · {}", "À SUIVRE · {}", "ALS NÄCHSTES · {}", "EN COLA · {}", state.queue.len()),
                &theme,
            ))
            .when(state.queue.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .child(crate::tr!(
                            "Clicca un brano di Spotify o usa “Aggiungi alla coda”: va nella coda di tutti.",
                            "Click a Spotify track or use “Add to queue”: it goes in everyone's queue.", "Clique em uma música do Spotify ou use “Adicionar à fila”: ela vai para a fila de todos.", "Cliquez sur un titre Spotify ou utilisez « Ajouter à la file d'attente » : il va dans la file de tous.", "Klick auf einen Spotify-Song oder nutze „Zur Warteschlange hinzufügen“: Er kommt in die gemeinsame Warteschlange.", "Haz clic en una canción de Spotify o usa «Añadir a la cola»: va a la cola de todos."
                        )),
                )
            })
            .children(state.queue.iter().enumerate().map(|(i, item)| {
                let removable = j.can_remove(&item.by);
                let remove = jam.clone();
                let id = item.item.clone();
                let group = SharedString::from(format!("jam-q-{i}"));
                div()
                    .id(SharedString::from(format!("jam-q-{i}")))
                    .group(group.clone())
                    .h(px(48.))
                    .px(px(8.))
                    .mx(px(-8.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .hover(|d| d.bg(theme.hover))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .one_line()
                                    .text_size(px(13.5))
                                    .text_color(theme.text)
                                    .child(item.track.title.clone()),
                            )
                            .child(
                                div()
                                    .one_line()
                                    .text_size(px(12.))
                                    .text_color(theme.muted)
                                    .child(crate::tr!(
                                        "{} · da {}",
                                        "{} · from {}", "{} · de {}", "{} · de {}", "{} · von {}", "{} · de {}",
                                        item.track.artists.join(", "),
                                        name_of(&item.by)
                                    )),
                            ),
                    )
                    .when(removable, |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("jam-q-x-{i}")))
                                .size(px(26.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .cursor_pointer()
                                .invisible()
                                .group_hover(group, |d| d.visible())
                                .hover(|d| d.bg(theme.hover))
                                .child(icon("close", 10., theme.muted))
                                .on_click(move |_: &ClickEvent, _, cx| {
                                    remove.update(cx, |j, cx| j.remove(&id, cx))
                                }),
                        )
                    })
            }));

        // The host decides what the others may do.
        let unfolded = self.jam_rules;
        let rules = host.then(|| {
            let row = |id: &'static str, text: String, on: bool, change: fn(&mut Permissions)| {
                let jam = jam.clone();
                div()
                    .id(id)
                    .h(px(38.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .child(div().text_size(px(13.)).text_color(theme.text).child(text))
                    .child(switch(on, &theme))
                    .on_click(move |_, _, cx| {
                        jam.update(cx, |j, cx| {
                            let mut p = j.permissions();
                            change(&mut p);
                            j.set_permissions(p, cx);
                        })
                    })
            };
            div()
                .flex()
                .flex_col()
                .child(
                    section(
                        crate::tr!(
                            "GLI ALTRI POSSONO",
                            "THE OTHERS CAN",
                            "OS OUTROS PODEM",
                            "LES AUTRES PEUVENT",
                            "DIE ANDEREN DÜRFEN",
                            "LOS DEMÁS PUEDEN"
                        ),
                        &theme,
                    )
                    .id("jam-rules")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.text_color(theme.text))
                    .child(icon(
                        if unfolded {
                            "chevron-up"
                        } else {
                            "chevron-down"
                        },
                        11.,
                        theme.faint,
                    ))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.jam_rules = !this.jam_rules;
                        cx.notify();
                    })),
                )
                .when(unfolded, |d| {
                    d.child(row(
                        "jam-can-skip",
                        crate::tr!(
                            "Saltare il brano",
                            "Skip the track",
                            "Pular a música",
                            "Passer le titre",
                            "Song überspringen",
                            "Saltar la canción"
                        ),
                        permissions.can_skip,
                        |p| p.can_skip = !p.can_skip,
                    ))
                    .child(row(
                        "jam-can-pause",
                        crate::tr!(
                            "Mettere in pausa e spostarsi",
                            "Pause and seek",
                            "Pausar e avançar",
                            "Mettre en pause et se déplacer",
                            "Pausieren und spulen",
                            "Pausar y moverse"
                        ),
                        permissions.can_pause,
                        |p| p.can_pause = !p.can_pause,
                    ))
                    .child(row(
                        "jam-can-remove",
                        crate::tr!(
                            "Togliere brani degli altri",
                            "Remove others' tracks",
                            "Remover músicas dos outros",
                            "Retirer les titres des autres",
                            "Songs der anderen entfernen",
                            "Quitar canciones de los demás"
                        ),
                        permissions.can_remove,
                        |p| p.can_remove = !p.can_remove,
                    ))
                })
        });

        let save = jam.clone();
        let clock = j.round_trip().map(|trip| {
            div()
                .pt(px(14.))
                .text_size(px(11.))
                .text_color(theme.faint)
                .child(crate::tr!(
                    "Collegamento: {} ms andata e ritorno",
                    "Connection: {} ms round trip",
                    "Conexão: {} ms ida e volta",
                    "Connexion : {} ms aller-retour",
                    "Verbindung: {} ms hin und zurück",
                    "Conexión: {} ms ida y vuelta",
                    trip
                ))
        });
        div()
            .flex()
            .flex_col()
            .child(head)
            .child(members)
            .children(now)
            .child(queue)
            .children(rules)
            .child(div().h(px(18.)))
            .child(
                button(
                    "jam-save",
                    crate::tr!(
                        "Salva la Jam come playlist",
                        "Save the jam as a playlist",
                        "Salvar a Jam como playlist",
                        "Enregistrer la Jam comme playlist",
                        "Jam als Playlist speichern",
                        "Guardar la Jam como playlist"
                    ),
                    false,
                    &theme,
                )
                .on_click(move |_, _, cx| save.update(cx, |j, cx| j.save_as_playlist(cx))),
            )
            .children(message)
            .children(clock)
            .into_any_element()
    }
}
