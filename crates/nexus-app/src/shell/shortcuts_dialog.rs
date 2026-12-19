//! The Keyboard Shortcuts dialog (`keyboard_shortcuts_dialog.dart`, commit
//! eec7d17): a search field over a table of the shortcuts, each key as a cap.
//! It sits in the app's draggable dialog frame; the table is
//! [`crate::shortcuts_help`].

use gpui::{
    ClickEvent, Context, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription,
    Window, div, prelude::FluentBuilder, px, relative, svg,
};
use gpui::{App, AppContext, FontWeight, Focusable};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::assets::IconName;
use crate::explorer::view::MONO;
use crate::shortcuts_help::{ShortcutEntry, filter};
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::dialog::{DraggableDialog, open_modal};

/// The share of the row each column takes (`Expanded(flex: ...)`). Dart gives
/// the header's `When` 4 and the rows' 5; the widths follow it.
const HEADER_FLEX: [f32; 4] = [4.0, 3.0, 4.0, 2.0];
const ROW_FLEX: [f32; 4] = [4.0, 3.0, 5.0, 2.0];

pub struct ShortcutsDialog {
    query: gpui::Entity<InputState>,
    text: String,
    _subscription: Subscription,
}

impl ShortcutsDialog {
    /// Opens the dialog over the window, the search field focused.
    pub fn open(window: &mut Window, cx: &mut App) -> gpui::Entity<ShortcutsDialog> {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Type to search in keybindings"));
        let focus = query.read(cx).focus_handle(cx);
        let content = cx.new(|cx| {
            let subscription = cx.subscribe_in(&query, window, |this: &mut ShortcutsDialog, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.text = input.read(cx).value().to_string();
                    cx.notify();
                }
            });
            ShortcutsDialog { query: query.clone(), text: String::new(), _subscription: subscription }
        });
        let dialog = cx.new(|cx| {
            DraggableDialog::new("Keyboard Shortcuts", content.clone(), window, cx)
                .icon(IconName::KeyboardOutlined, None)
                .min_size(600.0, 400.0)
                .max_size(1080.0, 640.0)
        });
        open_modal(window, cx, dialog, focus);
        content
    }

    /// How many rows the table shows now.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> usize {
        filter(&self.text).len()
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // `set_value` sends no change event: the text is cleared here too.
        self.text.clear();
        self.query.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// `_buildKeyCap`.
    fn key_cap(text: &'static str, p: &AppPalette) -> impl IntoElement {
        div()
            .flex_shrink_0()
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(3.0))
            .border_1()
            .border_color(p.adaptive(Rgba8::hex(0x3C3C3C)).hsla())
            .bg(p.adaptive(Rgba8::hex(0x2B2B2B)).hsla())
            .font_family(MONO)
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.adaptive(Rgba8::hex(0xCCCCCC)).hsla())
            .child(text)
    }

    fn header_cell(label: &'static str, flex: f32, total: f32, p: &AppPalette) -> impl IntoElement {
        div()
            .w(relative(flex / total))
            .flex_shrink_0()
            .font_family(MONO)
            .text_size(px(12.0))
            .font_weight(FontWeight::BOLD)
            .text_color(p.adaptive(Rgba8::hex(0xCCCCCC)).hsla())
            .child(label)
    }

    fn row(index: usize, item: &'static ShortcutEntry, p: &AppPalette) -> impl IntoElement {
        let total: f32 = ROW_FLEX.iter().sum();
        let source = match item.source {
            "Google Antigravity" => Rgba8::hex(0x4FC1FF),
            "Smart-E HE" => Rgba8::hex(0x98C379),
            _ => Rgba8::hex(0x888888),
        };
        let mut keys = div().flex().flex_row().items_center();
        for (i, key) in item.keys.iter().enumerate() {
            if i > 0 {
                keys = keys.child(div().px(px(3.0)).text_size(px(11.0)).text_color(p.adaptive(Rgba8::hex(0x888888)).hsla()).child("+"));
            }
            keys = keys.child(Self::key_cap(key, p));
        }
        div()
            .debug_selector(move || format!("shortcut_row:{index}"))
            .px(px(20.0))
            .py(px(7.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .bg(p.adaptive(Rgba8::hex(if index.is_multiple_of(2) { 0x181818 } else { 0x1C1C1C })).hsla())
            .border_b(px(0.8))
            .border_color(p.adaptive(Rgba8::hex(0x222222)).hsla())
            .child(
                div()
                    .w(relative(ROW_FLEX[0] / total))
                    .flex_shrink_0()
                    .truncate()
                    .font_family(MONO)
                    .text_size(px(12.0))
                    .text_color(p.adaptive(Rgba8::hex(0xCCCCCC)).hsla())
                    .child(item.command),
            )
            // `SingleChildScrollView(scrollDirection: horizontal)`: a long list of caps scrolls sideways.
            .child(
                div()
                    .id(("shortcut-keys", index))
                    .w(relative(ROW_FLEX[1] / total))
                    .flex_shrink_0()
                    .overflow_x_scroll()
                    .child(keys),
            )
            .child(
                div()
                    .w(relative(ROW_FLEX[2] / total))
                    .flex_shrink_0()
                    .truncate()
                    .font_family(MONO)
                    .text_size(px(11.0))
                    .text_color(p.adaptive(Rgba8::hex(0x7A7A7A)).hsla())
                    .child(item.when),
            )
            .child(
                div()
                    .w(relative(ROW_FLEX[3] / total))
                    .flex_shrink_0()
                    .truncate()
                    .font_family(MONO)
                    .text_size(px(11.0))
                    .text_color(p.adaptive(source).hsla())
                    .child(item.source),
            )
    }
}

impl Render for ShortcutsDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let grey = p.adaptive(Rgba8::hex(0x858585)).hsla();
        let field_fill = p.adaptive(Rgba8::hex(0x252526)).hsla();
        let rows = filter(&self.text);
        let header_total: f32 = HEADER_FLEX.iter().sum();

        let search = div()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .child(
                div()
                    .debug_selector(|| "shortcuts_search".to_string())
                    .flex_1()
                    .h(px(34.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(p.input_border.hsla())
                    .bg(field_fill)
                    .child(div().w(px(10.0)).flex_shrink_0())
                    .child(svg().path(IconName::Search.path()).size(px(16.0)).flex_shrink_0().text_color(grey))
                    .child(div().w(px(8.0)).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(MONO)
                            .text_size(px(13.0))
                            .child(Input::new(&self.query).appearance(false).bordered(false).focus_bordered(false)),
                    )
                    .when(!self.text.is_empty(), |d| {
                        d.child(
                            div()
                                .id("shortcuts-clear")
                                .debug_selector(|| "shortcuts_clear".to_string())
                                .size(px(24.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear(window, cx)))
                                .child(svg().path(IconName::Clear.path()).size(px(14.0)).text_color(grey)),
                        )
                    })
                    .child(div().w(px(8.0)).flex_shrink_0()),
            )
            .child(div().w(px(12.0)).flex_shrink_0())
            .child(
                // The box beside the field: two icons that do nothing, as in Dart.
                div()
                    .h(px(32.0))
                    .px(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .flex_shrink_0()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(p.input_border.hsla())
                    .bg(field_fill)
                    .child(svg().path(IconName::Keyboard.path()).size(px(16.0)).text_color(grey))
                    .child(div().w(px(6.0)).flex_shrink_0())
                    .child(svg().path(IconName::FilterList.path()).size(px(16.0)).text_color(grey)),
            );

        let header = div()
            .h(px(32.0))
            .px(px(20.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .bg(p.adaptive(Rgba8::hex(0x1E1E1E)).hsla())
            .border_b_1()
            .border_color(p.adaptive(Rgba8::hex(0x2D2D2D)).hsla())
            .child(Self::header_cell("Command", HEADER_FLEX[0], header_total, p))
            .child(Self::header_cell("Keybinding", HEADER_FLEX[1], header_total, p))
            .child(Self::header_cell("When", HEADER_FLEX[2], header_total, p))
            .child(Self::header_cell("Source", HEADER_FLEX[3], header_total, p));

        div()
            .debug_selector(|| "shortcuts_dialog".to_string())
            .size_full()
            .flex()
            .flex_col()
            .bg(p.adaptive(Rgba8::hex(0x181818)).hsla())
            .child(search)
            .child(header)
            .child(
                div()
                    .id("shortcuts-rows")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .children(rows.into_iter().enumerate().map(|(i, item)| Self::row(i, item, p))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::root::test_support::{modal_count, root_window};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    fn open(cx: &mut VisualTestContext) -> Entity<ShortcutsDialog> {
        let dialog = cx.update(ShortcutsDialog::open);
        cx.run_until_parked();
        dialog
    }

    #[gpui::test]
    fn it_opens_with_every_row_and_the_search_field_focused(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let dialog = open(cx);
        assert_eq!(modal_count(&root, cx), 1);
        assert_eq!(dialog.read_with(cx, |d, _| d.shown()), 53);
        assert!(cx.debug_bounds("shortcut_row:0").is_some());
        assert!(cx.debug_bounds("shortcuts_clear").is_none(), "nothing to clear yet");
        // Typing goes to the field.
        cx.simulate_input("palette");
        cx.run_until_parked();
        assert_eq!(dialog.read_with(cx, |d, _| d.shown()), 1);
        assert!(cx.debug_bounds("shortcut_row:0").is_some());
        assert!(cx.debug_bounds("shortcut_row:1").is_none());
    }

    #[gpui::test]
    fn a_query_with_no_match_shows_no_rows_and_the_clear_button_brings_all_back(cx: &mut TestAppContext) {
        let (_root, cx) = root_window(cx);
        let dialog = open(cx);
        cx.simulate_input("zzzz");
        cx.run_until_parked();
        assert_eq!(dialog.read_with(cx, |d, _| d.shown()), 0);
        assert!(cx.debug_bounds("shortcut_row:0").is_none());
        let clear = cx.debug_bounds("shortcuts_clear").expect("the clear button shows while there is text");
        cx.simulate_click(clear.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(dialog.read_with(cx, |d, _| d.shown()), 53);
        assert!(cx.debug_bounds("shortcuts_clear").is_none());
    }

    #[gpui::test]
    fn f1_and_ctrl_slash_open_it_once_and_not_under_another_dialog(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("f1");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        assert!(cx.debug_bounds("shortcuts_dialog").is_some());
        // The search field has the keyboard, so F1 is still the app's and a dialog is open: nothing more opens.
        cx.simulate_keystrokes("f1");
        cx.simulate_keystrokes("ctrl-/");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
        cx.simulate_keystrokes("ctrl-/");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        assert!(cx.debug_bounds("shortcuts_dialog").is_some());
    }

    #[gpui::test]
    fn the_palette_entry_opens_it(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-shift-p");
        cx.run_until_parked();
        cx.simulate_input("keyboard");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1, "the palette closed, the dialog is the only one");
        assert!(cx.debug_bounds("shortcuts_dialog").is_some());
    }

    #[gpui::test]
    fn escape_closes_it(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        open(cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
    }

    #[gpui::test]
    fn the_close_button_closes_it(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        open(cx);
        let bar = cx.debug_bounds("shortcuts_dialog").expect("the content is drawn");
        // The frame's close button (it has no selector) is at the right end of its 38 px title bar, above the content.
        cx.simulate_click(gpui::point(bar.right() - gpui::px(20.0), bar.top() - gpui::px(19.0)), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
    }
}
