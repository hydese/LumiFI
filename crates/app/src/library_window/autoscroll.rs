//! Scrolling with the wheel pressed, as in a browser: a middle click leaves a mark, and the page
//! under the mouse scrolls up or down, faster the further the mouse is from the mark. Another
//! click (or letting go after dragging) stops it.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    AnyElement, Context, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, ScrollHandle, ScrollWheelEvent, Styled, UniformListScrollHandle,
    Window, div, point, px,
};

use super::LibraryWindow;
use crate::theme::Theme;
use crate::widgets::icon;

/// How far one wheel notch moves, in lines of text (as without smoothing).
const WHEEL_STEP: f32 = 1.0;
/// How quickly the glide arrives, in seconds: each this long it covers about two thirds of the
/// way left (by the clock, so slow frames do not make it drag).
const GLIDE: f32 = 0.035;

/// How far the mouse can be from the mark without scrolling.
const STILL: f32 = 10.0;

thread_local! {
    /// The scrolling areas drawn in the last frame, which the wheel pressed can scroll.
    static SHOWN: RefCell<Vec<ScrollHandle>> = const { RefCell::new(Vec::new()) };
    /// Places drawn over the areas that use the wheel themselves (the player bar: volume).
    static OWN_WHEEL: RefCell<Vec<gpui::Bounds<Pixels>>> = const { RefCell::new(Vec::new()) };
    /// Handles for areas that have none of their own.
    static KEYED: RefCell<HashMap<String, ScrollHandle>> = RefCell::new(HashMap::new());
    /// The rows that scroll sideways drawn in the last frame.
    static SIDEWAYS: RefCell<Vec<ScrollHandle>> = const { RefCell::new(Vec::new()) };
}

/// A new frame of the library: the areas are counted again.
pub(super) fn new_frame() {
    SHOWN.with(|s| s.borrow_mut().clear());
    OWN_WHEEL.with(|s| s.borrow_mut().clear());
    SIDEWAYS.with(|s| s.borrow_mut().clear());
}

/// An invisible element filling its parent: there the wheel is left alone.
pub(super) fn own_wheel() -> impl IntoElement {
    gpui::canvas(
        |bounds, _, _| OWN_WHEEL.with(|s| s.borrow_mut().push(bounds)),
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A scrolling area being drawn: `.track_scroll(&shown(&handle))`.
pub(crate) fn shown(handle: &ScrollHandle) -> ScrollHandle {
    SHOWN.with(|s| s.borrow_mut().push(handle.clone()));
    handle.clone()
}

/// A list being drawn: `.track_scroll(shown_list(&handle))`.
pub(crate) fn shown_list(list: &UniformListScrollHandle) -> UniformListScrollHandle {
    SHOWN.with(|s| s.borrow_mut().push(list.0.borrow().base_handle.clone()));
    list.clone()
}

/// The handle of an area that has none of its own, being drawn.
pub(crate) fn keyed(key: &str) -> ScrollHandle {
    shown(&handle_for(key))
}

fn handle_for(key: &str) -> ScrollHandle {
    KEYED.with(|k| k.borrow_mut().entry(key.to_owned()).or_default().clone())
}

/// A row that scrolls sideways, being drawn: its handle, kept by `key`.
pub(crate) fn sideways(key: &str) -> ScrollHandle {
    let handle = handle_for(key);
    SIDEWAYS.with(|s| s.borrow_mut().push(handle.clone()));
    handle
}

/// The row under the mouse that can scroll sideways.
fn row_under(mouse: Point<Pixels>) -> Option<ScrollHandle> {
    SIDEWAYS.with(|s| {
        s.borrow()
            .iter()
            .find(|h| h.bounds().contains(&mouse) && h.max_offset().width > px(0.))
            .cloned()
    })
}

/// The innermost area under the mouse that can scroll up or down.
fn area_under(mouse: Point<Pixels>) -> Option<ScrollHandle> {
    SHOWN.with(|s| {
        s.borrow()
            .iter()
            .filter(|h| h.bounds().contains(&mouse) && h.max_offset().height > px(0.))
            .min_by(|a, b| {
                let size = |h: &ScrollHandle| {
                    let b = h.bounds();
                    f32::from(b.size.width) * f32::from(b.size.height)
                };
                size(a).total_cmp(&size(b))
            })
            .cloned()
    })
}

/// The mouse wheel, smooth: each notch moves the area's target, and the area glides there.
#[derive(Default)]
pub(super) struct Smooth {
    area: Option<ScrollHandle>,
    /// Gliding sideways (a row of cards), not up and down.
    sideways: bool,
    target: f32,
    last: Option<std::time::Instant>,
    moving: bool,
}

#[derive(Default)]
pub(super) struct Autoscroll {
    mark: Option<Point<Pixels>>,
    mouse: Point<Pixels>,
    /// Moved far while the wheel was held: letting go stops.
    dragged: bool,
    last: Option<std::time::Instant>,
    going: bool,
}

impl Autoscroll {
    pub(super) fn on(&self) -> bool {
        self.mark.is_some()
    }
}

impl LibraryWindow {
    pub(super) fn autoscroll_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.autoscroll.on() {
            self.stop_autoscroll(cx);
            return;
        }
        self.autoscroll.mark = Some(event.position);
        self.autoscroll.mouse = event.position;
        self.autoscroll.dragged = false;
        self.autoscroll.last = None;
        self.next_autoscroll(window, cx);
        cx.notify();
    }

    pub(super) fn autoscroll_move(&mut self, event: &MouseMoveEvent) {
        if let Some(mark) = self.autoscroll.mark {
            self.autoscroll.mouse = event.position;
            if (f32::from(event.position.y) - f32::from(mark.y)).abs() > 3.0 * STILL {
                self.autoscroll.dragged = event.pressed_button == Some(MouseButton::Middle);
            }
        }
    }

    pub(super) fn autoscroll_up(&mut self, _: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.autoscroll.dragged {
            self.stop_autoscroll(cx);
        }
    }

    pub(super) fn stop_autoscroll(&mut self, cx: &mut Context<Self>) {
        if self.autoscroll.on() {
            self.autoscroll = Autoscroll {
                going: self.autoscroll.going,
                ..Default::default()
            };
            cx.notify();
        }
    }

    fn next_autoscroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One chain of steps at a time, however often it is started and stopped.
        if std::mem::replace(&mut self.autoscroll.going, true) {
            return;
        }
        cx.on_next_frame(window, |this, window, cx| {
            this.autoscroll.going = false;
            if this.autoscroll_tick(cx) {
                this.next_autoscroll(window, cx);
            }
        });
        cx.notify();
    }

    /// One step: false when it has stopped.
    fn autoscroll_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mark) = self.autoscroll.mark else {
            return false;
        };
        let now = std::time::Instant::now();
        let frames = self
            .autoscroll
            .last
            .replace(now)
            .map_or(1.0, |t| now.duration_since(t).as_secs_f32() * 60.0);
        let distance = f32::from(self.autoscroll.mouse.y) - f32::from(mark.y);
        if distance.abs() > STILL {
            // Points each sixtieth of a second: slow near the mark, quick far from it.
            let speed = (distance.abs() - STILL) / 6.0;
            let speed = speed * (1.0 + speed / 40.0);
            let step = speed.min(120.0) * distance.signum() * frames.min(4.0);
            if let Some(area) = area_under(self.autoscroll.mouse) {
                let offset = area.offset();
                let lowest = -f32::from(area.max_offset().height);
                let y = (f32::from(offset.y) - step).clamp(lowest, 0.0);
                area.set_offset(point(offset.x, px(y)));
                cx.notify();
            }
        }
        true
    }

    /// The mark where the middle click was, while scrolling.
    pub(super) fn render_autoscroll(&self, theme: &Theme) -> Option<AnyElement> {
        let mark = self.autoscroll.mark?;
        let size = px(28.);
        Some(
            gpui::deferred(
                div()
                    .absolute()
                    .left(mark.x - size / 2.)
                    .top(mark.y - size / 2.)
                    .size(size)
                    .rounded_full()
                    .bg(theme.raised)
                    .border_1()
                    .border_color(theme.hairline)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(div().h(px(9.)).child(icon("triangle-up", 8., theme.text)))
                    .child(div().h(px(9.)).child(icon("triangle-down", 8., theme.text))),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// A wheel notch over the library. True when it was taken (an area under the mouse glides);
    /// false leaves it to the area itself (touchpads, sideways, Ctrl for the zoom).
    pub(super) fn smooth_wheel(
        &mut self,
        event: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let gpui::ScrollDelta::Lines(lines) = event.delta else {
            return false;
        };
        // In "modalità prestazioni" the areas move on their own, at once.
        if self.autoscroll.on() || event.modifiers.secondary() || crate::widgets::plain() {
            return false;
        }
        // Shift and the wheel, or a wheel that tilts: the row of cards under the mouse slides.
        if event.modifiers.shift || lines.x != 0.0 {
            let Some(row) = row_under(event.position) else {
                return false;
            };
            let notch = if lines.x != 0.0 { -lines.x } else { lines.y };
            let step = notch * f32::from(window.line_height()) * 4.0;
            self.glide_row(row, step, window, cx);
            return true;
        }
        if OWN_WHEEL.with(|s| s.borrow().iter().any(|b| b.contains(&event.position))) {
            return false;
        }
        let Some(area) = area_under(event.position) else {
            return false;
        };
        let lowest = -f32::from(area.max_offset().height);
        let gliding = self.smooth.moving
            && self
                .smooth
                .area
                .as_ref()
                .is_some_and(|a| a.bounds() == area.bounds());
        let from = if gliding {
            self.smooth.target
        } else {
            f32::from(area.offset().y)
        };
        let step = lines.y * f32::from(window.line_height()) * WHEEL_STEP;
        self.smooth.target = (from + step).clamp(lowest, 0.0);
        self.smooth.area = Some(area);
        self.smooth.sideways = false;
        self.start_glide(window, cx);
        true
    }

    /// Slides a row of cards by `step` (positive: back to the start), gliding.
    pub(super) fn glide_row(
        &mut self,
        row: ScrollHandle,
        step: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lowest = -f32::from(row.max_offset().width);
        if crate::widgets::plain() {
            let offset = row.offset();
            let x = (f32::from(offset.x) + step).clamp(lowest, 0.0);
            row.set_offset(point(px(x), offset.y));
            cx.notify();
            return;
        }
        let gliding = self.smooth.moving
            && self.smooth.sideways
            && self
                .smooth
                .area
                .as_ref()
                .is_some_and(|a| a.bounds() == row.bounds());
        let from = if gliding {
            self.smooth.target
        } else {
            f32::from(row.offset().x)
        };
        self.smooth.target = (from + step).clamp(lowest, 0.0);
        self.smooth.area = Some(row);
        self.smooth.sideways = true;
        self.start_glide(window, cx);
    }

    /// Each step comes with the screen's own frame, just before it is drawn: a timer of ours would
    /// fall now early and now late, and the page would shake.
    fn start_glide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.smooth.moving {
            self.smooth.moving = true;
            self.next_glide(window, cx);
        }
    }

    fn next_glide(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_next_frame(window, |this, window, cx| {
            if this.smooth_tick(cx) {
                this.next_glide(window, cx);
            }
        });
        cx.notify();
    }

    /// One frame of the glide: false when it has arrived.
    fn smooth_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(area) = self.smooth.area.clone() else {
            self.smooth.moving = false;
            return false;
        };
        let offset = area.offset();
        let sideways = self.smooth.sideways;
        let y = f32::from(if sideways { offset.x } else { offset.y });
        let now = std::time::Instant::now();
        let dt = self
            .smooth
            .last
            .map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32());
        self.smooth.last = Some(now);
        let left = self.smooth.target - y;
        let done = left.abs() < 0.5;
        let part = 1.0 - (-dt / crate::tune::value("glide", GLIDE)).exp();
        let next = if done {
            self.smooth.target
        } else {
            y + left * part
        };
        area.set_offset(if sideways {
            point(px(next), offset.y)
        } else {
            point(offset.x, px(next))
        });
        cx.notify();
        if done {
            self.smooth = Smooth::default();
        }
        !done
    }
}
