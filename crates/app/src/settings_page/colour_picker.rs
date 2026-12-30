//! A colour chosen with three sliders (hue, saturation, lightness), under the row it is for: the
//! custom theme's colours, an accent of one's own, the colour of the fades.

use crate::zoom::px;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Rgba, StatefulInteractiveElement, Styled, div, hsla, linear_color_stop,
    linear_gradient, prelude::*,
};

use super::SettingsPage;
use crate::settings::Settings;
use crate::theme::Theme;
use crate::themes::{self, Custom};
use crate::widgets::{SlideEvent, icon, slider};

/// What a colour is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Slot {
    Ground,
    Surface,
    Text,
    Accent,
    Fade,
}

/// The picker open now. The colour is kept as the sliders have it: a grey has no hue of its own.
#[derive(Clone, Copy)]
pub(super) struct Picker {
    slot: Slot,
    /// Hue, saturation, lightness, 0 to 1.
    parts: [f32; 3],
    /// The slider held.
    held: Option<usize>,
}

impl Picker {
    fn colour(&self) -> Rgba {
        let [h, s, l] = self.parts;
        hsla(h, s, l, 1.).into()
    }
}

fn put(slot: Slot, colour: Rgba, value: &mut Settings) {
    let hex = themes::hex(colour);
    match slot {
        Slot::Accent => value.accent = hex,
        Slot::Fade => value.glow_colour = hex,
        Slot::Ground | Slot::Surface | Slot::Text => {
            let Some(mut custom) = Custom::read(&value.library_theme) else {
                return;
            };
            match slot {
                Slot::Ground => custom.ground = colour,
                Slot::Surface => custom.surface = colour,
                _ => custom.text = colour,
            }
            value.library_theme = custom.write();
            value.custom_theme = value.library_theme.clone();
        }
    }
}

impl SettingsPage {
    /// A round button with a colour in it, that opens the picker on it (or closes it).
    pub(super) fn colour_button(
        &self,
        id: &'static str,
        slot: Slot,
        colour: Rgba,
        selected: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .size(px(28.))
            .flex_none()
            .rounded_full()
            .border_2()
            .border_color(if selected {
                theme.text
            } else {
                theme.hairline_strong
            })
            .p(px(3.))
            .cursor_pointer()
            .child(
                div()
                    .size_full()
                    .rounded_full()
                    .bg(colour)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("edit", 10., themes::ink(colour))),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if this.picker.is_some_and(|p| p.slot == slot) {
                    this.picker = None;
                } else {
                    let Hsla { h, s, l, .. } = colour.into();
                    this.picker = Some(Picker {
                        slot,
                        parts: [h, s, l],
                        held: None,
                    });
                    this.change(cx, |v| put(slot, colour, v));
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The three sliders, when the picker is open on one of `slots`.
    pub(super) fn colour_picker(
        &self,
        slots: &[Slot],
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = self.picker.filter(|p| slots.contains(&p.slot))?;
        let [h, s, l] = picker.parts;
        let now = picker.colour();
        let line = |i: usize, name: &'static str, cx: &mut Context<Self>| {
            // What each slider goes through, with the other two as they are.
            let stops: Vec<Hsla> = match i {
                0 => (0..=6)
                    .map(|k| hsla(k as f32 / 6., 0.85, 0.55, 1.))
                    .collect(),
                1 => vec![hsla(h, 0., l, 1.), hsla(h, 1., l, 1.)],
                _ => vec![hsla(h, s, 0., 1.), hsla(h, s, 0.5, 1.), hsla(h, s, 1., 1.)],
            };
            let pieces = stops.len() - 1;
            let at = picker.parts[i];
            let bar = div().w_full().h(px(22.)).flex().items_center().child(
                div()
                    .relative()
                    .w_full()
                    .h(px(10.))
                    .flex()
                    .children((0..pieces).map(|k| {
                        div()
                            .flex_1()
                            .h_full()
                            .when(k == 0, |d| d.rounded_l(px(5.)))
                            .when(k + 1 == pieces, |d| d.rounded_r(px(5.)))
                            // Over the edge of the next one: no line between them.
                            .when(k + 1 < pieces, |d| d.mr(px(-1.)))
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(stops[k], 0.),
                                linear_color_stop(stops[k + 1], 1.),
                            ))
                    }))
                    .child(
                        div()
                            .absolute()
                            .top(px(-4.))
                            .left(gpui::relative(at))
                            .ml(px(-9.))
                            .size(px(18.))
                            .rounded_full()
                            .border_2()
                            .border_color(gpui::white())
                            .shadow_sm()
                            .bg(if i == 0 {
                                hsla(h, 0.85, 0.55, 1.)
                            } else {
                                now.into()
                            }),
                    ),
            );
            let this = cx.entity().downgrade();
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .w(px(96.))
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .child(name),
                )
                .child(div().flex_1().child(slider(
                    ("colour-part", i),
                    picker.held == Some(i),
                    bar,
                    move |event, _, cx| {
                        let _ = this.update(cx, |this, cx| {
                            let Some(open) = &mut this.picker else {
                                return;
                            };
                            match event {
                                SlideEvent::Move(to) => {
                                    open.parts[i] = to;
                                    open.held = Some(i);
                                }
                                // The program takes the colour when the slider is let go.
                                SlideEvent::End(to) => {
                                    open.parts[i] = to;
                                    open.held = None;
                                    let (slot, colour) = (open.slot, open.colour());
                                    this.change(cx, |v| put(slot, colour, v));
                                }
                            }
                            cx.notify();
                        });
                    },
                )))
        };
        Some(
            div()
                .w_full()
                .p(px(14.))
                .rounded(px(12.))
                .bg(theme.hover)
                .flex()
                .items_center()
                .gap(px(16.))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .size(px(58.))
                                .rounded(px(14.))
                                .border_1()
                                .border_color(theme.hairline_strong)
                                .bg(now),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.muted)
                                .child(themes::hex(now)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(line(0, crate::i18n::t("Tinta"), cx))
                        .child(line(1, crate::i18n::t("Saturazione"), cx))
                        .child(line(2, crate::i18n::t("Luminosità"), cx)),
                )
                .into_any_element(),
        )
    }
}
