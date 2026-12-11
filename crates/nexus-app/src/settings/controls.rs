//! The parts the rows of the Settings page are made of.

use gpui::{Div, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div, px};
use nexus_core::settings::TabStyle;

use crate::theme::palette::AppPalette;

/// Width of a row's label (`SizedBox(width: 140)`).
pub const LABEL_WIDTH: f32 = 140.0;
/// Width of a dropdown (`SizedBox(width: 280)`).
pub const CONTROL_WIDTH: f32 = 280.0;

/// `SizedBox(height: ..)` between the parts of the page.
pub fn space(height: f32) -> Div {
    div().h(px(height)).flex_shrink_0()
}

/// `_buildSettingsSection`: the title and the line under it, across the
/// page.
pub fn section_title(title: &'static str, p: &AppPalette) -> impl IntoElement {
    div()
        .debug_selector(move || format!("settings_section:{title}"))
        .flex()
        .flex_col()
        .flex_shrink_0()
        .child(div().text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(p.primary.hsla()).child(title))
        .child(div().mt(px(4.0)).h(px(1.0)).w_full().bg(p.input_border.hsla()))
}

/// The label in front of a control.
pub fn row_label(label: &'static str, p: &AppPalette) -> Div {
    div().w(px(LABEL_WIDTH)).flex_shrink_0().text_size(px(12.0)).text_color(p.text.hsla()).child(label)
}

/// A label and a 280 px control (a `Row` of two `SizedBox`).
pub fn control_row(label: &'static str, selector: &'static str, control: impl IntoElement, p: &AppPalette) -> Div {
    div().flex().flex_row().items_center().flex_shrink_0().child(row_label(label, p)).child(
        div().debug_selector(move || selector.to_string()).w(px(CONTROL_WIDTH)).flex_shrink_0().child(control),
    )
}

/// A sentence under a section title or a control (11 px, muted).
pub fn note(text: impl Into<SharedString>, p: &AppPalette) -> Div {
    div().flex_shrink_0().text_size(px(11.0)).text_color(p.muted().hsla()).child(text.into())
}

/// `itemLabel` of the Tab Width dropdown.
pub fn tab_width_label(width: &i64) -> String {
    if *width == 0 { "Auto (fit label)".to_string() } else { format!("Fixed {width} px") }
}

/// The sentence under "Session Tabs" that describes the style in use.
pub fn tab_style_note(style: TabStyle) -> &'static str {
    match style {
        TabStyle::Pill => {
            "Tab aktif memakai pill terangkat. Tombol tutup (×) pada tab tidak aktif hanya muncul saat hover agar bar tetap bersih."
        }
        TabStyle::Classic => "Tab datar dengan garis bawah berwarna pada tab aktif dan tombol tutup (×) di setiap tab.",
        TabStyle::Attached => {
            "Tab aktif menyatu langsung dengan area di bawahnya, sedangkan tombol Close All dibuat netral agar tidak tertekan tidak sengaja."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widths_are_darts() {
        assert_eq!((LABEL_WIDTH, CONTROL_WIDTH), (140.0, 280.0));
    }

    #[test]
    fn a_tab_width_reads_as_dart_shows_it() {
        assert_eq!(tab_width_label(&0), "Auto (fit label)");
        assert_eq!(tab_width_label(&200), "Fixed 200 px");
    }

    #[test]
    fn each_tab_style_has_darts_sentence() {
        assert_eq!(
            tab_style_note(TabStyle::Pill),
            "Tab aktif memakai pill terangkat. Tombol tutup (×) pada tab tidak aktif hanya muncul saat hover agar bar tetap bersih."
        );
        assert_eq!(
            tab_style_note(TabStyle::Classic),
            "Tab datar dengan garis bawah berwarna pada tab aktif dan tombol tutup (×) di setiap tab."
        );
        assert_eq!(
            tab_style_note(TabStyle::Attached),
            "Tab aktif menyatu langsung dengan area di bawahnya, sedangkan tombol Close All dibuat netral agar tidak tertekan tidak sengaja."
        );
    }
}
