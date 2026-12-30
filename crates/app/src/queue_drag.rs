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
        chip(self.title.clone(), window, cx)
    }
}

/// The chip under the mouse while something is dragged.
fn chip(title: SharedString, window: &mut Window, cx: &mut gpui::App) -> gpui::Div {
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
        .child(title)
}

/// A pinned Spotify playlist being dragged in the sidebar to put it somewhere else.
#[derive(Clone)]
pub struct PinDrag {
    pub id: String,
    pub title: SharedString,
}

impl Render for PinDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        chip(self.title.clone(), window, cx)
    }
}

/// Tracks being dragged onto a playlist (in the sidebar or the Spotify playlists page).
#[derive(Clone)]
pub struct TracksDrag {
    pub paths: Vec<std::path::PathBuf>,
    pub title: SharedString,
    /// Dragged from a Spotify playlist that can be changed: its id and the row, to move it.
    pub from: Option<(String, usize)>,
}

impl Render for TracksDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = if self.paths.len() > 1 {
            SharedString::from(crate::tr!(
                "{} brani",
                "{} songs",
                "{} músicas",
                "{} titres",
                "{} Songs",
                "{} canciones",
                self.paths.len()
            ))
        } else {
            self.title.clone()
        };
        chip(title, window, cx)
    }
}
