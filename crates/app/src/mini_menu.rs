//! The mini player's right-click menu. The strip is only 72 points tall, so the menu is a small
//! window of its own, opened where the mouse is. It closes as soon as it loses focus.

use gpui::{
    App, AppContext, Bounds, ClickEvent, Context, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, Render, SharedString, StatefulInteractiveElement,
    Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div,
    prelude::*, px, size,
};

use crate::settings::{Dock, Settings, mini_scales, settings};
use crate::theme::Theme;
use crate::widgets::icon;

const WIDTH: f32 = 230.0;
const ROW: f32 = 28.0;
const SEPARATOR: f32 = 9.0;

#[derive(Clone)]
enum Entry {
    Header(&'static str),
    Item {
        label: SharedString,
        checked: bool,
        action: Choice,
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
}

fn entries(value: &Settings, cx: &App) -> Vec<Entry> {
    let mut list = vec![Entry::Header(crate::i18n::t("Dimensione"))];
    for &scale in mini_scales(value.mini_style) {
        list.push(Entry::Item {
            label: format!("{}%", (scale * 100.0).round()).into(),
            checked: (value.mini_scale - scale).abs() < 0.01,
            action: Choice::Scale(scale),
        });
    }
    list.push(Entry::Separator);
    list.push(Entry::Header(crate::i18n::t("Posizione")));
    for (label, dock) in [
        (crate::i18n::t("Libera"), Dock::Free),
        (crate::i18n::t("Agganciata in alto"), Dock::Top),
        (crate::i18n::t("Agganciata in basso"), Dock::Bottom),
    ] {
        list.push(Entry::Item {
            label: label.into(),
            checked: value.mini_dock == dock,
            action: Choice::Dock(dock),
        });
    }
    list.push(Entry::Item {
        label: crate::i18n::t("Sempre in primo piano").into(),
        checked: value.always_on_top,
        action: Choice::OnTop,
    });
    list.push(Entry::Separator);
    // The skin on, if any (the skins are chosen in the settings).
    if let Some(skin) = crate::skin::active(cx).read(cx).skin.clone() {
        list.push(Entry::Item {
            label: format!("Skin: {}", skin.name).into(),
            checked: true,
            action: Choice::Settings,
        });
        list.push(Entry::Separator);
    }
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

/// The strip's "⋯" menu: the equalizer and the docked queue.
fn more_entries(value: &Settings, cx: &App) -> Vec<Entry> {
    vec![
        Entry::Item {
            label: crate::i18n::t("Equalizzatore").into(),
            checked: crate::windows::equalizer_is_open(cx),
            action: Choice::Equalizer,
        },
        Entry::Item {
            label: crate::i18n::t("Coda").into(),
            checked: value.strip_queue,
            action: Choice::Queue,
        },
    ]
}

/// Which menu: the right-click one, or the strip's "⋯".
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Full,
    More,
}

fn list_for(kind: Kind, value: &Settings, cx: &App) -> Vec<Entry> {
    match kind {
        Kind::Full => entries(value, cx),
        Kind::More => more_entries(value, cx),
    }
}

fn height(list: &[Entry]) -> f32 {
    12.0 + list
        .iter()
        .map(|e| match e {
            Entry::Separator => SEPARATOR,
            Entry::Header(_) => 24.0,
            Entry::Item { .. } => ROW,
        })
        .sum::<f32>()
}

/// Opens the menu at `at` (screen coordinates), kept inside `area` (the visible screen) when
/// known: near the bottom it opens upwards, near the right edge to the left.
pub fn open(at: Point<Pixels>, area: Option<Bounds<Pixels>>, kind: Kind, cx: &mut App) {
    let value = settings(cx).read(cx).value.clone();
    let list = list_for(kind, &value, cx);
    let width = if kind == Kind::More { 180.0 } else { WIDTH };
    let menu = size(px(width), px(height(&list)));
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
    let bounds = Bounds::new(origin, menu);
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
        window_background: WindowBackgroundAppearance::Opaque,
        window_decorations: Some(gpui::WindowDecorations::Client),
        app_id: Some("lumifi".into()),
        ..Default::default()
    };
    if let Err(error) = cx.open_window(options, |window, cx| {
        cx.new(|cx| MiniMenu::new(kind, window, cx))
    }) {
        log::warn!("cannot open the mini player menu: {error}");
    }
}

pub struct MiniMenu {
    kind: Kind,
    focus: FocusHandle,
    _subscriptions: Vec<gpui::Subscription>,
}

impl MiniMenu {
    fn new(kind: Kind, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        let subscriptions = vec![cx.observe_window_activation(window, |_, window, _| {
            // Clicked elsewhere: go away.
            if !window.is_window_active() {
                window.remove_window();
            }
        })];
        Self {
            kind,
            focus,
            _subscriptions: subscriptions,
        }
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
        }
    }
}

impl Render for MiniMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(window, cx);
        let value = settings(cx).read(cx).value.clone();
        let list = list_for(self.kind, &value, cx);
        div()
            .id("mini-menu")
            .track_focus(&self.focus)
            .size_full()
            .p(px(6.))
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
                        .flex()
                        .items_center()
                        .child(div().w_full().h(px(1.)).bg(theme.hairline))
                        .into_any_element(),
                    Entry::Header(text) => div()
                        .h(px(24.))
                        .px(px(10.))
                        .flex()
                        .items_end()
                        .pb(px(3.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.faint)
                        .child(text)
                        .into_any_element(),
                    Entry::Item {
                        label,
                        checked,
                        action,
                    } => div()
                        .id(("mini-menu-item", i))
                        .h(px(ROW))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|d| d.bg(theme.hover))
                        .child(
                            div()
                                .w(px(14.))
                                .when(checked, |d| d.child(icon("check", 13., theme.accent_text))),
                        )
                        .child(label)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.choose(action, window, cx)
                        }))
                        .into_any_element(),
                }
            }))
    }
}
