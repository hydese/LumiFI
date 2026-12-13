//! The library's zoom (Ctrl + / Ctrl −): its sizes are in points of a rem that grows with it.

use gpui::{Rems, Window, rems};

/// `points` at the library's zoom (normal size: 16 points to the rem).
pub fn px(points: f32) -> Rems {
    rems(points / 16.0)
}

/// How much the window is zoomed (1 = normal).
pub fn factor(window: &Window) -> f32 {
    f32::from(window.rem_size()) / 16.0
}

/// The window's width in zoomed points.
pub fn width(window: &Window) -> f32 {
    f32::from(window.viewport_size().width) / factor(window)
}

thread_local! {
    /// When the zoom last changed, for the "110 %" badge.
    static CHANGED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    /// Ctrl + wheel movement not yet turned into a zoom step (touchpads move in small bits).
    static WHEEL: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// How long the badge stays on screen.
const BADGE_TIME: std::time::Duration = std::time::Duration::from_millis(1300);

/// Shows the badge again and hides it when its time is up.
pub fn changed(cx: &mut gpui::App) {
    CHANGED.with(|c| c.set(Some(std::time::Instant::now())));
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(BADGE_TIME + std::time::Duration::from_millis(50))
            .await;
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// Ctrl + wheel zooms the window, before anything inside it can scroll.
/// Put it in a canvas so it is registered while the window paints.
pub fn listen_for_wheel(window: &mut Window) {
    window.on_mouse_event(
        |e: &gpui::ScrollWheelEvent, phase, window: &mut Window, cx: &mut gpui::App| {
            if phase != gpui::DispatchPhase::Capture || !e.modifiers.secondary() {
                return;
            }
            cx.stop_propagation();
            let lines = match e.delta {
                gpui::ScrollDelta::Lines(d) => d.y,
                gpui::ScrollDelta::Pixels(d) => f32::from(d.y) / f32::from(window.line_height()),
            };
            let total = WHEEL.with(|w| w.get()) + lines;
            let steps = total.trunc() as i32;
            WHEEL.with(|w| w.set(total - steps as f32));
            if steps != 0 {
                crate::actions::zoom_by(steps.signum(), cx);
            }
        },
    );
}

/// The "110 %" badge, while the zoom has just changed.
pub fn badge(window: &Window, theme: &crate::theme::Theme) -> Option<gpui::AnyElement> {
    use gpui::{IntoElement, ParentElement, Styled, div};
    let shown = CHANGED.with(|c| c.get())?.elapsed() < BADGE_TIME;
    if !shown {
        return None;
    }
    let percent = (factor(window) * 100.0).round();
    let label = if percent == 100.0 {
        crate::i18n::t("100 % (predefinito)").to_string()
    } else {
        format!("{percent} %")
    };
    Some(
        gpui::deferred(
            div()
                .absolute()
                .top(gpui::px(72.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(gpui::px(16.))
                        .py(gpui::px(8.))
                        .rounded_full()
                        .bg(theme.raised)
                        .border_1()
                        .border_color(theme.hairline)
                        .shadow(crate::widgets::accent_halo(theme, 18.))
                        .text_size(gpui::px(14.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(format!("{} {label}", crate::i18n::t("Zoom"))),
                ),
        )
        .with_priority(3)
        .into_any_element(),
    )
}
