//! Drawing a skin in the mini player's window: every element where `skin.json` puts it, in
//! design points scaled like the rest of the mini player (through `u`).

use std::rc::Rc;

use gpui::{
    AnyElement, Context, ExternalPaths, FontWeight, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ObjectFit, ParentElement, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img, prelude::*, px,
};
use lumifi_engine::format_time;

use super::{Drag, MiniPlayer, u};
use crate::actions::*;
use crate::platform;
use crate::queue::Repeat;
use crate::skin::{Action, Align, Bar, Button, Element, Kind, Show, Skin, TextSource, TimeMode};
use crate::theme::Theme;
use crate::widgets::{icon, slider};

impl MiniPlayer {
    pub(super) fn render_skin(
        &mut self,
        skin: &Rc<Skin>,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let paused = self.playback.read(cx).shown_paused();
        let hovered = self.hovered;
        let visible = move |e: &Element| match e.show {
            Show::Always => true,
            Show::Hover => hovered,
            Show::Rest => !hovered,
            Show::Playing => !paused,
            Show::Paused => paused,
        };
        let font = skin
            .font
            .clone()
            .map(SharedString::from)
            .unwrap_or_else(|| crate::theme::ui_font(cx));
        let mut children: Vec<AnyElement> = Vec::new();
        for (index, element) in skin.elements.iter().enumerate() {
            if !visible(element) {
                continue;
            }
            let body = self.skin_element(index, element, theme, window, cx);
            let mut place = div()
                .absolute()
                .left(u(element.x))
                .top(u(element.y))
                .opacity(element.opacity);
            if let Some(w) = element.width {
                place = place.w(u(w));
            }
            if let Some(h) = element.height {
                place = place.h(u(h));
            }
            children.push(place.child(body).into_any_element());
        }
        let error = self.skin_error.clone().filter(|_| self.creator);
        div()
            .id("mini-player")
            .key_context(crate::actions::PLAYER_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .when(cfg!(target_os = "macos"), |root| match skin.shape {
                crate::skin::Shape::Ellipse => root.rounded(u(skin.width.min(skin.height) / 2.0)),
                _ => root.rounded(u(skin.corner_radius)),
            })
            // A mask draws only where its picture is: no colour behind it.
            .when(!matches!(skin.shape, crate::skin::Shape::Mask(_)), |root| {
                root.bg(skin.background.unwrap_or(theme.surface))
            })
            .text_color(theme.text)
            .font_family(font)
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                this.set_hovered(*hovered, window, cx)
            }))
            // Back over the window after a leave gpui did not hear: no hover event comes.
            .on_mouse_move(cx.listener(|this, _: &gpui::MouseMoveEvent, window, cx| {
                if !this.hovered {
                    this.set_hovered(true, window, cx)
                }
            }))
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                let delta = event.delta;
                this.playback.update(cx, |p, cx| p.wheel_volume(delta, cx));
                save_volume(cx);
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                if !crate::skin::take_dropped(&paths, cx) {
                    this.playback.update(cx, |p, cx| p.open_paths(paths, cx));
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::open_menu))
            .child(
                div()
                    .id("drag-layer")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, window, _| {
                        platform::start_drag(window)
                    }),
            )
            .children(skin.background_image.clone().map(|path| {
                img(path)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
            }))
            .children(children)
            // Creator mode: what is wrong with the last save, over the last version that worked.
            .children(error.map(|error| {
                div()
                    .absolute()
                    .left(px(6.))
                    .right(px(6.))
                    .bottom(px(6.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(gpui::rgba(0xb3261ee6))
                    .text_color(gpui::rgb(0xffffff))
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .child(error)
            }))
            .into_any_element()
    }

    fn skin_element(
        &mut self,
        index: usize,
        element: &Element,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &element.kind {
            Kind::Cover { radius } => self
                .cover_press(
                    div()
                        .id(("skin-cover", index))
                        .size_full()
                        .rounded(u(*radius))
                        .overflow_hidden()
                        .child(self.cover(px(radius * self.scale), theme, cx)),
                    cx,
                )
                .into_any_element(),
            Kind::Text { source, style } => {
                let text = self.skin_text(source, cx);
                let text = if style.uppercase {
                    SharedString::from(text.to_uppercase())
                } else {
                    text
                };
                let width = element.width.unwrap_or(100.0);
                let make_line = || {
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(u(style.size))
                        .line_height(u(style.size * 1.35))
                        .text_color(style.color)
                        .font_weight(FontWeight(style.weight as f32))
                        .when_some(style.font.clone(), |d, f| d.font_family(f))
                        .child(text.clone())
                };
                let row = div()
                    .w(u(width))
                    .overflow_hidden()
                    .flex()
                    .when(style.align == Align::Center, |d| d.justify_center())
                    .when(style.align == Align::Right, |d| d.justify_end());
                let toggles_time = matches!(
                    source,
                    TextSource::Time(TimeMode::Elapsed | TimeMode::Remaining)
                );
                let body = if style.scroll {
                    let font = gpui::Font {
                        weight: FontWeight(style.weight as f32),
                        ..gpui::font(
                            style
                                .font
                                .clone()
                                .unwrap_or_else(|| crate::theme::text_font().to_string()),
                        )
                    };
                    let size = px(style.size * self.scale);
                    let run = gpui::TextRun {
                        len: text.len(),
                        font,
                        color: style.color.into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let measured = f32::from(
                        window
                            .text_system()
                            .shape_line(text.clone(), size, &[run], None)
                            .width,
                    );
                    let room = width * self.scale;
                    if measured > room + 0.5 {
                        row.child(self.ticker(make_line(), make_line(), measured, &text, index))
                            .into_any_element()
                    } else {
                        row.child(make_line()).into_any_element()
                    }
                } else {
                    row.child(make_line().truncate()).into_any_element()
                };
                if toggles_time {
                    // A click on the time swaps time gone and time left, as on the strip.
                    div()
                        .id(("skin-time", index))
                        .cursor_pointer()
                        .child(body)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                            this.remaining = !this.remaining;
                            cx.notify();
                        }))
                        .into_any_element()
                } else {
                    body
                }
            }
            Kind::Progress(bar) => {
                let fraction = self.progress(cx);
                let this = cx.entity().downgrade();
                slider(
                    ("skin-progress", index),
                    matches!(self.drag, Drag::Seek(_)),
                    self.skin_bar(bar, fraction, element),
                    move |event, _, cx| {
                        let _ = this.update(cx, |this, cx| this.slide_seek(event, cx));
                    },
                )
                .into_any_element()
            }
            Kind::Volume(bar) => {
                let playback = self.playback.read(cx);
                let volume = if playback.shown_muted() {
                    0.0
                } else {
                    playback.shown_volume()
                };
                let this = cx.entity().downgrade();
                slider(
                    ("skin-volume", index),
                    self.drag == Drag::Volume,
                    self.skin_bar(bar, volume, element),
                    move |event, _, cx| {
                        let _ = this.update(cx, |this, cx| this.slide_volume(event, cx));
                    },
                )
                .into_any_element()
            }
            Kind::Button(button) => self.skin_button(index, button, cx),
            // With an id: gpui plays animated images (GIF, WebP) only when they have one.
            Kind::Image { src, radius } => img(src.clone())
                .size_full()
                .rounded(u(*radius))
                .object_fit(ObjectFit::Fill)
                .id(("skin-image", index))
                .into_any_element(),
            Kind::Rect {
                color,
                border,
                border_color,
                radius,
            } => div()
                .size_full()
                .bg(*color)
                .rounded(u(*radius))
                .when(*border > 0.0, |d| {
                    d.border(u(*border)).border_color(*border_color)
                })
                .into_any_element(),
            Kind::Spectrum {
                bars,
                color,
                gap,
                radius,
            } => {
                let levels = if self.spectrum.len() == *bars {
                    self.spectrum.clone()
                } else {
                    vec![-84.0; *bars]
                };
                div()
                    .size_full()
                    .flex()
                    .items_end()
                    .gap(u(*gap))
                    .children(levels.into_iter().map(|db| {
                        let level = ((db + 72.0) / 72.0).clamp(0.04, 1.0);
                        div()
                            .flex_1()
                            .h(gpui::relative(level))
                            .rounded(u(*radius))
                            .bg(*color)
                    }))
                    .into_any_element()
            }
        }
    }

    fn skin_text(&self, source: &TextSource, cx: &Context<Self>) -> SharedString {
        let playback = self.playback.read(cx);
        let now = playback.shown_now();
        let total = now.and_then(|n| n.duration);
        let gone = match (self.drag, total) {
            (Drag::Seek(at), Some(total)) => total.mul_f32(at),
            _ => playback.shown_position(),
        };
        let (title, artist) = self.titles(cx);
        match source {
            TextSource::Title => title,
            TextSource::Artist => artist,
            TextSource::Album => now.and_then(|n| n.album.clone()).unwrap_or_default(),
            TextSource::TitleArtist => format!("{title} · {artist}").into(),
            TextSource::Fixed(text) => text.clone().into(),
            TextSource::Time(mode) => {
                let left = total.map(|t| t.saturating_sub(gone));
                // A click on a time swaps gone and left.
                let mode = match (*mode, self.remaining) {
                    (TimeMode::Elapsed, true) => TimeMode::Remaining,
                    (TimeMode::Remaining, true) => TimeMode::Elapsed,
                    (m, _) => m,
                };
                match mode {
                    TimeMode::Elapsed => format_time(gone).into(),
                    TimeMode::Remaining => left
                        .map(|l| format!("−{}", format_time(l)))
                        .unwrap_or_else(|| "–:––".into())
                        .into(),
                    TimeMode::Total => total
                        .map(format_time)
                        .unwrap_or_else(|| "–:––".into())
                        .into(),
                    TimeMode::Both => format!(
                        "{} / {}",
                        format_time(gone),
                        total.map(format_time).unwrap_or_else(|| "–:––".into())
                    )
                    .into(),
                }
            }
        }
    }

    /// A line too long for its room glides like the strip's title: once when the track starts,
    /// over and over with the mouse on the player.
    fn ticker(
        &self,
        line: gpui::Div,
        again: gpui::Div,
        width: f32,
        text: &str,
        index: usize,
    ) -> AnyElement {
        use gpui::{Animation, AnimationExt};
        let gap = 40.0 * self.scale;
        let cycle = width + gap;
        let pause = 1.5;
        let total = pause + cycle / (30.0 * self.scale);
        let animation = Animation::new(std::time::Duration::from_secs_f32(total));
        let animation = if self.hovered {
            animation.repeat()
        } else {
            animation
        };
        let start = pause / total;
        div()
            .flex()
            .relative()
            .child(line)
            .child(div().flex_none().w(px(gap)))
            .child(again)
            .with_animation(
                SharedString::from(format!("skin-ticker-{index}-{text}-{}", self.hover_epoch)),
                animation,
                move |el, t| {
                    let moved = ((t - start) / (1.0 - start)).clamp(0.0, 1.0);
                    el.left(px(-cycle * moved))
                },
            )
            .into_any_element()
    }

    /// A bar of the skin at `fraction`: track, filled part and knob, as colors or pictures.
    fn skin_bar(&self, bar: &Bar, fraction: f32, element: &Element) -> AnyElement {
        let fraction = fraction.clamp(0.0, 1.0);
        let knob = bar.knob.as_ref().map(|k| k.size).unwrap_or(0.0);
        let height = element.height.unwrap_or(bar.thickness.max(knob) + 6.0);
        let track = match &bar.track_image {
            Some(path) => img(path.clone())
                .size_full()
                .object_fit(ObjectFit::Fill)
                .into_any_element(),
            None => div()
                .size_full()
                .rounded(u(bar.radius))
                .bg(bar.track)
                .into_any_element(),
        };
        let fill = match &bar.fill_image {
            // The picture is cut, not squeezed: it shows as far as the bar is filled.
            Some(path) => div()
                .h_full()
                .w(gpui::relative(fraction))
                .overflow_hidden()
                .child(
                    img(path.clone())
                        .h_full()
                        .w(u(element.width.unwrap_or(100.0)))
                        .object_fit(ObjectFit::Fill),
                )
                .into_any_element(),
            None => div()
                .h_full()
                .w(gpui::relative(fraction))
                .rounded(u(bar.radius))
                .bg(bar.fill)
                .into_any_element(),
        };
        div()
            .w_full()
            .h(u(height))
            .flex()
            .items_center()
            .child(
                div()
                    .w_full()
                    .h(u(bar.thickness))
                    .relative()
                    .child(div().absolute().inset_0().child(track))
                    .child(div().absolute().inset_0().child(fill))
                    .children(bar.knob.as_ref().map(|k| {
                        let knob = div()
                            .absolute()
                            .top(u(bar.thickness / 2.0 - k.size / 2.0))
                            .left(gpui::relative(fraction))
                            .ml(u(-k.size / 2.0))
                            .size(u(k.size));
                        match &k.image {
                            Some(path) => knob
                                .child(img(path.clone()).size_full().object_fit(ObjectFit::Contain))
                                .into_any_element(),
                            None => knob.rounded_full().bg(k.color).into_any_element(),
                        }
                    })),
            )
            .into_any_element()
    }

    fn skin_button(&self, index: usize, button: &Button, cx: &mut Context<Self>) -> AnyElement {
        let playback = self.playback.read(cx);
        let repeat = playback.repeat();
        let on = match button.action {
            Action::PlayPause => !playback.shown_paused(),
            Action::Shuffle => playback.shown_shuffled(),
            Action::Repeat => repeat != Repeat::Off,
            Action::Mute => playback.shown_muted(),
            Action::Pin => self.settings.read(cx).value.always_on_top,
            Action::Equalizer => crate::windows::equalizer_is_open(cx),
            _ => false,
        };
        let group = SharedString::from(format!("skin-button-{index}"));
        let picture = |path: &std::path::PathBuf| {
            img(path.clone())
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Contain)
        };
        let base = if on {
            button.image_on.as_ref().or(button.image.as_ref())
        } else {
            button.image.as_ref()
        };
        let icon_name = button
            .icon
            .as_deref()
            .map(|name| match (name, button.action) {
                ("play", Action::PlayPause) if on => "pause",
                ("repeat", Action::Repeat) if repeat == Repeat::One => "repeat-one",
                ("volume", Action::Mute) if on => "volume-off",
                (name, _) => name,
            });
        let lit = on
            && matches!(
                button.action,
                Action::Shuffle | Action::Repeat | Action::Pin | Action::Equalizer
            );
        let action = button.action;
        div()
            .id(("skin-button", index))
            .group(group.clone())
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(u(button.radius))
            .cursor_pointer()
            .when_some(button.background, |d, bg| d.bg(bg))
            .when_some(button.background_hover, |d, bg| d.hover(|d| d.bg(bg)))
            .children(base.map(&picture))
            .children(button.image_hover.as_ref().map(|path| {
                picture(path)
                    .opacity(0.)
                    .group_hover(group.clone(), |s| s.opacity(1.))
            }))
            .children(button.image_pressed.as_ref().map(|path| {
                picture(path)
                    .opacity(0.)
                    .group_active(group.clone(), |s| s.opacity(1.))
            }))
            .children(icon_name.map(|name| {
                icon(
                    name,
                    button.icon_size * self.scale,
                    if lit { button.color_on } else { button.color },
                )
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    this.run_skin_action(action, event, window, cx)
                }),
            )
            .into_any_element()
    }

    fn run_skin_action(
        &mut self,
        action: Action,
        event: &gpui::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dispatch = |a: Box<dyn gpui::Action>, window: &mut Window, cx: &mut Context<Self>| {
            window.dispatch_action(a, cx)
        };
        match action {
            Action::PlayPause => dispatch(Box::new(TogglePlay), window, cx),
            Action::Previous => dispatch(Box::new(Previous), window, cx),
            Action::Next => dispatch(Box::new(Next), window, cx),
            Action::Shuffle => dispatch(Box::new(ToggleShuffle), window, cx),
            Action::Repeat => dispatch(Box::new(CycleRepeat), window, cx),
            Action::Mute => dispatch(Box::new(ToggleMute), window, cx),
            Action::Library => dispatch(Box::new(ToggleLibrary), window, cx),
            Action::Settings => dispatch(Box::new(OpenSettings), window, cx),
            Action::Pin => dispatch(Box::new(ToggleOnTop), window, cx),
            Action::Quit => dispatch(Box::new(Quit), window, cx),
            Action::Equalizer => cx.defer(crate::windows::toggle_equalizer),
            Action::Menu => {
                let at = window.bounds().origin + event.position();
                let area =
                    platform::work_area(window).or_else(|| window.display(cx).map(|d| d.bounds()));
                cx.defer(move |cx| crate::mini_menu::open(at, area, cx));
            }
        }
    }
}
