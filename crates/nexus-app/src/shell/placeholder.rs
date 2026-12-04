//! Pages not built yet: one honest centred line, no controls (spec 7.1).

use gpui::{Context, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px};

use crate::theme::Theme;

pub struct Placeholder {
    text: SharedString,
}

impl Placeholder {
    pub fn new(page_name: &str) -> Self {
        Placeholder { text: format!("The {page_name} page is not built yet.").into() }
    }
}

impl Render for Placeholder {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .text_color(p.muted().hsla())
            .child(self.text.clone())
    }
}
