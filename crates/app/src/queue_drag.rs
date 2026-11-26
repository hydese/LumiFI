//! Dragging a track in a queue (the library's and the strip's) to put it somewhere else.

use gpui::{
    Context, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px,
};

use crate::theme::Theme;

/// What is being dragged: the track's place in the queue and what the chip under the mouse says.
#[derive(Clone)]
pub struct QueueDrag {
    pub position: usize,
    pub title: SharedString,
}

impl Render for QueueDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(window, cx);
        div()
            .px(px(10.))
            .py(px(6.))
            .max_w(px(260.))
            .truncate()
            .rounded(px(6.))
            .bg(theme.raised)
            .border_1()
            .border_color(theme.hairline_strong)
            .shadow_md()
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text)
            .font_family(crate::theme::ui_font(cx))
            .child(self.title.clone())
    }
}
