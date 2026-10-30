#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCaptionAction {
    Minimize,
    MaximizeOrRestore,
    Close,
}

pub struct WindowCaptionButtons;

impl WindowCaptionButtons {
    pub const BUTTONS: &'static [(&'static str, WindowCaptionAction)] = &[
        ("─", WindowCaptionAction::Minimize),
        ("□", WindowCaptionAction::MaximizeOrRestore),
        ("✕", WindowCaptionAction::Close),
    ];
}

#[cfg(feature = "gui")]
pub fn render_window_caption_buttons(palette: crate::theme::app_theme::AppPalette) -> gpui::Div {
    use gpui::prelude::*;
    use gpui::{div, px, rgb};

    let mut row = div().flex().items_center().gap(px(4.0));
    for (glyph, action) in WindowCaptionButtons::BUTTONS {
        let is_close = *action == WindowCaptionAction::Close;
        row = row.child(
            div()
                .w(px(28.0))
                .h(px(24.0))
                .rounded(px(3.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(rgb(if is_close {
                    palette.error_color
                } else {
                    palette.text_color
                }))
                .child(*glyph),
        );
    }
    row
}
