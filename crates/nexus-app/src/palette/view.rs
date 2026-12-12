//! The palette card: search header, rows and badges
//! (`command_palette.dart`, `palette_widgets.dart`).

use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext, BoxShadow, Context, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Window, div, point, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::assets::IconName;
use crate::palette::items::{PaletteEntry, filter};
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::dialog::{Backdrop, ModalOptions, close_modal, open_modal_with, swallow_mouse_down};

/// `PaletteFrame` defaults.
const WIDTH: f32 = 620.0;
const MAX_BODY_HEIGHT: f32 = 380.0;
const TOP_MARGIN: f32 = 60.0;
/// `PaletteRow.extent`: the row height including its bottom divider.
pub const ROW_HEIGHT: f32 = 53.0;

/// `PaletteColors.local` and `.ssh`.
fn badge_colour(p: &AppPalette, entry: &PaletteEntry) -> Rgba8 {
    match entry {
        PaletteEntry::Session { local: true, .. } => p.adaptive(Rgba8::hex(0x64B5F6)),
        PaletteEntry::Session { local: false, .. } => p.adaptive(Rgba8::hex(0xFF7043)),
        _ => p.primary,
    }
}

/// Moves the selection one row, stopping at the ends (Dart clamps).
pub fn move_selection(selected: usize, shown: usize, delta: i32) -> usize {
    if shown == 0 {
        return 0;
    }
    (selected as i64 + i64::from(delta)).clamp(0, shown as i64 - 1) as usize
}

type PaletteSelectCallback = Rc<dyn Fn(PaletteEntry, &mut Window, &mut App)>;

pub struct CommandPalette {
    entries: Vec<PaletteEntry>,
    shown: Vec<usize>,
    selected: usize,
    input: Entity<InputState>,
    scroll: ScrollHandle,
    on_select: PaletteSelectCallback,
    _subscription: Subscription,
}

impl CommandPalette {
    /// Opens the palette over `entries`. Choosing a row closes it and calls
    /// `on_select`; Escape or a click outside closes it without.
    pub fn open(
        window: &mut Window,
        cx: &mut App,
        entries: Vec<PaletteEntry>,
        on_select: impl Fn(PaletteEntry, &mut Window, &mut App) + 'static,
    ) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Type a command or search sessions..."));
        let focus = input.read(cx).focus_handle(cx);
        let palette = cx.new(|cx| {
            let subscription = cx.subscribe_in(&input, window, |this: &mut CommandPalette, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value();
                    this.shown = filter(&this.entries, &query);
                    this.selected = 0;
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
            });
            CommandPalette {
                shown: filter(&entries, ""),
                entries,
                selected: 0,
                input: input.clone(),
                scroll: ScrollHandle::new(),
                on_select: Rc::new(on_select),
                _subscription: subscription,
            }
        });
        // The barrier is transparent (`barrierColor: Colors.transparent`).
        let options = ModalOptions { backdrop: Backdrop::Clear, ..Default::default() };
        open_modal_with(window, cx, AnyView::from(palette), focus, options);
    }

    fn choose(&self, entry: PaletteEntry, window: &mut Window, cx: &mut App) {
        close_modal(window, cx);
        (self.on_select)(entry, window, cx);
    }

    fn choose_selected(&self, window: &mut Window, cx: &mut App) {
        if let Some(&i) = self.shown.get(self.selected) {
            self.choose(self.entries[i].clone(), window, cx);
        }
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        match e.keystroke.key.as_str() {
            "up" | "down" => {
                let delta = if e.keystroke.key == "down" { 1 } else { -1 };
                self.selected = move_selection(self.selected, self.shown.len(), delta);
                self.scroll.scroll_to_item(self.selected);
                cx.notify();
                cx.stop_propagation();
            }
            "enter" => {
                // Ctrl+Enter opens the selected session's web UI in Dart
                // (`_onCtrlEnter`); the web UI is not part of Stage 1B.
                if !m.control {
                    self.choose_selected(window, cx);
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn render_row(&self, row: usize, entry: &PaletteEntry, p: &AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = row == self.selected;
        let accent = p.primary;
        let entry_for_click = entry.clone();
        div()
            .id(("palette-row", row))
            .relative()
            .h(px(ROW_HEIGHT))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .cursor_pointer()
            .when(selected, |d| d.bg(accent.with_alpha(0.08).hsla()))
            .on_click(cx.listener(move |this, _, window, cx| this.choose(entry_for_click.clone(), window, cx)))
            // The 3 px accent bar on the left of the selected row.
            .child(div().w(px(3.0)).h_full().flex_shrink_0().when(selected, |d| d.bg(accent.hsla())))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .pl(px(10.0))
                    .pr(px(16.0))
                    .child(
                        div()
                            .size(px(32.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(if selected { accent.with_alpha(0.35) } else { p.input_border }.hsla())
                            .bg(if selected { accent.with_alpha(0.15) } else { p.surface_secondary() }.hsla())
                            .child(
                                svg()
                                    .path(entry.icon().path())
                                    .size(px(16.0))
                                    .text_color(if selected { accent } else { p.text }.hsla()),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ml(px(14.0))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(p.primary_text().hsla())
                                    .child(entry.label()),
                            )
                            .child(
                                div()
                                    .mt(px(2.0))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_size(px(11.0))
                                    .text_color(if selected { accent } else { p.muted() }.hsla())
                                    .child(entry.subtitle()),
                            ),
                    )
                    .when_some(entry.badge(), |d, text| d.child(div().ml(px(8.0)).child(badge(text, badge_colour(p, entry))))),
            )
            // Bottom divider across the whole row.
            .child(div().absolute().bottom_0().left_0().right_0().h(px(1.0)).bg(p.input_border.hsla()))
    }
}

/// `PaletteBadge`: an outlined 10 px caption.
pub(crate) fn badge(text: &'static str, colour: Rgba8) -> impl IntoElement {
    div()
        .px(px(7.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(colour.with_alpha(0.45).hsla())
        .bg(colour.with_alpha(0.12).hsla())
        .text_size(px(10.0))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(colour.hsla())
        .child(text)
}

impl Render for CommandPalette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let body = if self.shown.is_empty() {
            div()
                .p(px(24.0))
                .text_color(p.muted().hsla())
                .child("No matching commands or sessions")
                .into_any_element()
        } else {
            div()
                .id("palette-rows")
                .max_h(px(MAX_BODY_HEIGHT))
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(self.shown.iter().enumerate().map(|(row, &i)| self.render_row(row, &self.entries[i], p, cx)))
                .into_any_element()
        };
        div().size_full().flex().flex_col().items_center().px(px(40.0)).child(swallow_mouse_down(
            div()
                .id("command-palette")
                .mt(px(TOP_MARGIN))
                .w(px(WIDTH))
                .max_w_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .rounded(px(10.0))
                .bg(p.surface.hsla())
                .border_1()
                .border_color(p.input_border.hsla())
                .shadow(vec![BoxShadow {
                    color: Rgba8 { r: 0, g: 0, b: 0, a: 0x80 }.hsla(),
                    offset: point(px(0.0), px(10.0)),
                    blur_radius: px(20.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                // Before the input sees them: arrows move the selection,
                // Enter chooses.
                .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.on_key(e, window, cx)))
                .child(
                    div()
                        .px(px(16.0))
                        .py(px(14.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .child(svg().path(IconName::Search.path()).size(px(20.0)).flex_shrink_0().text_color(p.primary.hsla()))
                        .child(
                            div()
                                .flex_1()
                                .ml(px(12.0))
                                .text_size(px(14.0))
                                .child(Input::new(&self.input).appearance(false).bordered(false).focus_bordered(false)),
                        ),
                )
                .child(div().h(px(1.0)).w_full().bg(p.input_border.hsla()))
                .child(body),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selection_stops_at_both_ends() {
        assert_eq!(move_selection(0, 5, -1), 0);
        assert_eq!(move_selection(0, 5, 1), 1);
        assert_eq!(move_selection(4, 5, 1), 4);
        assert_eq!(move_selection(3, 0, 1), 0);
    }
}
