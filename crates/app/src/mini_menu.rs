//! The mini player's right-click menu. The strip is only 72 points tall, so the menu is a small
//! window of its own, opened where the mouse is. It closes as soon as it loses focus.

use gpui::{
    App, AppContext, Bounds, ClickEvent, Context, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Point, Render, SharedString, Size,
    StatefulInteractiveElement, Styled, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, div, prelude::*, px, size,
};

use crate::settings::{Dock, Settings, mini_scales, settings};
use crate::theme::Theme;
use crate::widgets::icon;

const WIDTH: f32 = 300.0;
const ROW: f32 = 30.0;
/// A row of choices side by side (size, position).
const CHOICE_ROW: f32 = 36.0;
const SEPARATOR: f32 = 9.0;
const PAD: f32 = 6.0;
const RADIUS: f32 = 14.0;

#[derive(Clone)]
enum Entry {
    Item {
        label: SharedString,
        checked: bool,
        action: Choice,
    },
    /// A label and its choices side by side, the one in use lit.
    Choices {
        label: &'static str,
        options: Vec<(SharedString, bool, Choice)>,
    },
    /// "Aspetto": the look in use; a click opens the list of looks under it.
    Looks {
        current: SharedString,
        open: bool,
    },
    Separator,
}

#[derive(Clone, Copy)]
enum Choice {
    Scale(f32),
    OnTop,
    Dock(Dock),
    Settings,
    Equalizer,
    Queue,
    Library,
    Quit,
    /// LumiFi's own strip, no skin.
    Strip,
    /// One of the installed skins, by its place in [`MiniMenu::skins`].
    Skin(usize),
}

/// The installed skins that load, as (folder, name), sorted by name.
fn skin_list() -> Vec<(String, SharedString)> {
    let mut list: Vec<(String, SharedString)> = crate::skin::installed()
        .into_iter()
        .filter_map(|(folder, skin)| Some((folder, skin.ok()?.name.into())))
        .collect();
    list.sort_by_key(|(_, name)| name.to_lowercase());
    list
}

/// The menu: the equalizer; size, position and on top; the look; settings, library, quit.
fn entries(
    value: &Settings,
    skins: &[(String, SharedString)],
    looks_open: bool,
    cx: &App,
) -> Vec<Entry> {
    let mut list = vec![Entry::Item {
        label: crate::i18n::t("Equalizzatore").into(),
        checked: crate::windows::equalizer_is_open(cx),
        action: Choice::Equalizer,
    }];
    // The queue docked under the strip (also a click on the strip's title, or Q).
    if value.skin.is_empty() && value.mini_style == crate::settings::MiniStyle::Strip {
        list.push(Entry::Item {
            label: crate::i18n::t("Coda").into(),
            checked: value.strip_queue,
            action: Choice::Queue,
        });
    }
    list.extend([
        Entry::Separator,
        Entry::Choices {
            label: crate::i18n::t("Dimensione"),
            options: mini_scales(value.mini_style)
                .iter()
                .map(|&scale| {
                    (
                        format!("{}%", (scale * 100.0).round()).into(),
                        (value.mini_scale - scale).abs() < 0.01,
                        Choice::Scale(scale),
                    )
                })
                .collect(),
        },
        Entry::Choices {
            label: crate::i18n::t("Posizione"),
            options: [
                (crate::i18n::t("Libera"), Dock::Free),
                (crate::i18n::t("In alto"), Dock::Top),
                (crate::i18n::t("In basso"), Dock::Bottom),
            ]
            .into_iter()
            .map(|(label, dock)| (label.into(), value.mini_dock == dock, Choice::Dock(dock)))
            .collect(),
        },
        Entry::Item {
            label: crate::i18n::t("Sempre in primo piano").into(),
            checked: value.always_on_top,
            action: Choice::OnTop,
        },
    ]);
    // The look: LumiFi's strip or one of the installed skins, so a skin is never a dead end.
    let creator = crate::skin::active(cx).read(cx).is_creator();
    let on_strip = value.skin.is_empty() && !creator;
    let current = if on_strip {
        crate::i18n::t("Striscia").into()
    } else {
        skins
            .iter()
            .find(|(folder, _)| !creator && value.skin == *folder)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| crate::i18n::t("Skin").into())
    };
    list.push(Entry::Looks {
        current,
        open: looks_open,
    });
    if looks_open {
        list.push(Entry::Item {
            label: crate::i18n::t("Striscia").into(),
            checked: on_strip,
            action: Choice::Strip,
        });
        for (i, (folder, name)) in skins.iter().enumerate() {
            list.push(Entry::Item {
                label: name.clone(),
                checked: !creator && value.skin == *folder,
                action: Choice::Skin(i),
            });
        }
    }
    list.push(Entry::Separator);
    for (label, action) in [
        (crate::i18n::t("Impostazioni…"), Choice::Settings),
        (crate::i18n::t("Torna alla libreria"), Choice::Library),
        (crate::i18n::t("Esci da LumiFi"), Choice::Quit),
    ] {
        list.push(Entry::Item {
            label: label.into(),
            checked: false,
            action,
        });
    }
    list
}

fn height(list: &[Entry]) -> f32 {
    2.0 * PAD
        + list
            .iter()
            .map(|e| match e {
                Entry::Separator => SEPARATOR,
                Entry::Choices { .. } => CHOICE_ROW,
                Entry::Item { .. } | Entry::Looks { .. } => ROW,
            })
            .sum::<f32>()
}

/// Where a menu of `menu` size goes for a click at `at`, kept inside `area` (the visible
/// screen) when known: near the bottom it opens upwards, near the right edge to the left.
fn place(at: Point<Pixels>, area: Option<Bounds<Pixels>>, menu: Size<Pixels>) -> Bounds<Pixels> {
    let mut origin = at;
    if let Some(area) = area {
        let right = area.origin.x + area.size.width;
        let bottom = area.origin.y + area.size.height;
        if origin.x + menu.width > right {
            origin.x = (at.x - menu.width).max(area.origin.x);
        }
        if origin.y + menu.height > bottom {
            origin.y = (at.y - menu.height).max(area.origin.y);
        }
    }
    Bounds::new(origin, menu)
}

/// Opens the menu at `at` (screen coordinates), kept inside `area` when known.
pub fn open(at: Point<Pixels>, area: Option<Bounds<Pixels>>, cx: &mut App) {
    let value = settings(cx).read(cx).value.clone();
    let skins = skin_list();
    // The window is as tall as the menu with the looks open, so opening them never resizes it
    // (a resize lands a frame late and the menu jumped). The card sits at the top of it, or at
    // the bottom when it opens upwards; the rest is see-through.
    let list = entries(&value, &skins, true, cx);
    let bounds = place(at, area, size(px(WIDTH), px(height(&list))));
    let upward = bounds.origin.y < at.y;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // The mini player's screen: without it gpui on Windows opens the menu as a big window on
        // the primary screen when the mini player is on another one.
        display_id: crate::windows::display_at(at, cx),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        focus: true,
        show: true,
        // The menu draws its own rounded card.
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(gpui::WindowDecorations::Client),
        app_id: Some("lumifi".into()),
        ..Default::default()
    };
    if let Err(error) = cx.open_window(options, |window, cx| {
        crate::platform::opened(window, cx);
        cx.new(|cx| MiniMenu::new(skins, upward, window, cx))
    }) {
        log::warn!("cannot open the mini player menu: {error}");
    }
}

pub struct MiniMenu {
    /// The installed skins, read once when the menu opens.
    skins: Vec<(String, SharedString)>,
    /// The list of looks is open.
    looks_open: bool,
    /// It opened upwards from the mouse: the card sits at the bottom of the window.
    upward: bool,
    focus: FocusHandle,
    _subscriptions: Vec<gpui::Subscription>,
}

impl MiniMenu {
    fn new(
        skins: Vec<(String, SharedString)>,
        upward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::platform::no_system_frame(window);
        let focus = cx.focus_handle();
        window.focus(&focus);
        let subscriptions = vec![cx.observe_window_activation(window, |_, window, _| {
            // Clicked elsewhere: go away.
            if !window.is_window_active() {
                window.remove_window();
            }
        })];
        Self {
            skins,
            looks_open: false,
            upward,
            focus,
            _subscriptions: subscriptions,
        }
    }

    /// Opens or closes the list of looks.
    fn toggle_looks(&mut self, cx: &mut Context<Self>) {
        self.looks_open = !self.looks_open;
        cx.notify();
    }

    fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        window.remove_window();
        let settings = settings(cx);
        match choice {
            Choice::Scale(scale) => {
                settings.update(cx, |s, cx| s.update(cx, |v| v.mini_scale = scale))
            }
            Choice::OnTop => settings.update(cx, |s, cx| {
                s.update(cx, |v| v.always_on_top = !v.always_on_top)
            }),
            Choice::Dock(dock) => settings.update(cx, |s, cx| s.update(cx, |v| v.mini_dock = dock)),
            Choice::Equalizer => cx.defer(crate::windows::toggle_equalizer),
            Choice::Queue => {
                settings.update(cx, |s, cx| s.update(cx, |v| v.strip_queue = !v.strip_queue))
            }
            // Called directly: an action sent from here would go to this menu, which is
            // already closed, and get lost.
            Choice::Settings => cx.defer(|cx| crate::windows::open_settings(None, cx)),
            Choice::Library => cx.defer(crate::windows::toggle_library),
            Choice::Quit => cx.defer(crate::actions::quit),
            Choice::Strip => settings.update(cx, |s, cx| {
                s.update(cx, |v| {
                    v.skin = String::new();
                    v.skin_folder = None;
                    v.mini_style = crate::settings::MiniStyle::Strip;
                })
            }),
            Choice::Skin(i) => {
                if let Some((folder, _)) = self.skins.get(i).cloned() {
                    settings.update(cx, |s, cx| {
                        s.update(cx, |v| {
                            v.skin = folder;
                            v.skin_folder = None;
                        })
                    })
                }
            }
        }
    }
}

impl Render for MiniMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(window, cx);
        let value = settings(cx).read(cx).value.clone();
        let list = entries(&value, &self.skins, self.looks_open, cx);
        let looks_open = self.looks_open;
        let card = div()
            .id("mini-menu")
            .w_full()
            .flex_none()
            .p(px(PAD))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .rounded(px(RADIUS))
            .bg(theme.raised)
            .border_1()
            .border_color(theme.hairline_strong)
            .text_color(theme.text)
            .text_size(px(13.))
            .font_family(crate::theme::ui_font(cx))
            .flex()
            .flex_col()
            .children(list.into_iter().enumerate().map(|(i, entry)| {
                match entry {
                    Entry::Separator => div()
                        .h(px(SEPARATOR))
                        .px(px(4.))
                        .flex()
                        .items_center()
                        .child(div().w_full().h(px(1.)).bg(theme.hairline))
                        .into_any_element(),
                    Entry::Choices { label, options } => div()
                        .h(px(CHOICE_ROW))
                        .pl(px(10.))
                        .pr(px(2.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().flex_none().text_color(theme.muted).child(label))
                        .child(
                            div()
                                .p(px(2.))
                                .flex()
                                .gap(px(2.))
                                .rounded(px(9.))
                                .bg(theme.hover)
                                .children(options.into_iter().enumerate().map(
                                    |(j, (text, on, action))| {
                                        div()
                                            .id(("mini-menu-choice", i * 16 + j))
                                            .h(px(24.))
                                            .px(px(7.))
                                            .flex()
                                            .items_center()
                                            .rounded(px(7.))
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .when(on, |d| {
                                                d.bg(theme.raised)
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.text)
                                            })
                                            .when(!on, |d| {
                                                d.text_color(theme.muted)
                                                    .hover(|d| d.text_color(theme.text))
                                            })
                                            .child(text)
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, window, cx| {
                                                    this.choose(action, window, cx)
                                                },
                                            ))
                                    },
                                )),
                        )
                        .into_any_element(),
                    Entry::Looks { current, open } => div()
                        .id("mini-menu-looks")
                        .h(px(ROW))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|d| d.bg(theme.hover))
                        .child(crate::i18n::t("Aspetto"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_color(theme.muted)
                                .child(current)
                                .child(icon(
                                    if open { "chevron-up" } else { "chevron-down" },
                                    11.,
                                    theme.muted,
                                )),
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_looks(cx)))
                        .into_any_element(),
                    Entry::Item {
                        label,
                        checked,
                        action,
                    } => {
                        // The looks under "Aspetto" are set in a little.
                        let look = looks_open && matches!(action, Choice::Strip | Choice::Skin(_));
                        div()
                            .id(("mini-menu-item", i))
                            .h(px(ROW))
                            .pl(px(if look { 20. } else { 10. }))
                            .pr(px(10.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|d| d.bg(theme.hover))
                            .when(look, |d| d.text_color(theme.muted))
                            .when(look && checked, |d| d.text_color(theme.text))
                            .child(label)
                            .when(checked, |d| d.child(icon("check", 13., theme.accent_text)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.choose(action, window, cx)
                            }))
                            .into_any_element()
                    }
                }
            }));
        // The window around the card: see-through; a click there closes the menu.
        div()
            .id("mini-menu-window")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .when(self.upward, |d| d.justify_end())
            .on_mouse_down(MouseButton::Left, |_, window, _| window.remove_window())
            .child(card)
    }
}
