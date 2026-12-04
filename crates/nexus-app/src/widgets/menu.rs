//! Right-click popup menus (`palette_widgets.dart` `showPaletteMenu`,
//! `PaletteMenuItem`, `PaletteMenuDivider`): a flat card with a thin border,
//! plain rows with right-aligned shortcuts, no animation.

use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext, BoxShadow, Context, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Pixels, Point, Render, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, anchored,
    div, point, prelude::FluentBuilder, px, svg,
};

use crate::theme::Theme;
use crate::theme::palette::Rgba8;
use crate::widgets::dialog::{close_modal, open_clear_modal};

/// `PaletteMenuColors`: fixed whatever the theme.
const BACKGROUND: Rgba8 = Rgba8::hex(0x22252C);
const BORDER: Rgba8 = Rgba8::hex(0x3A3E47);
const DIVIDER: Rgba8 = Rgba8::hex(0x33363E);
const HIGHLIGHT: Rgba8 = Rgba8::hex(0x2F3D52);
const ROW_HEIGHT: f32 = 30.0;
const DIVIDER_HEIGHT: f32 = 9.0;

#[derive(Clone)]
pub enum MenuItem {
    Action {
        label: SharedString,
        /// An asset path such as `IconName::Terminal.path()`.
        icon: Option<&'static str>,
        shortcut: Option<&'static str>,
        enabled: bool,
        on_click: Rc<dyn Fn(&mut Window, &mut App)>,
    },
    Divider,
}

impl MenuItem {
    fn is_selectable(&self) -> bool {
        matches!(self, MenuItem::Action { enabled: true, .. })
    }
}

/// The next enabled row from `from` in direction `delta` (+1 / -1), skipping
/// dividers and disabled rows; `None` when there is none that way. From no
/// selection, +1 finds the first and -1 the last.
pub fn next_enabled(items: &[MenuItem], from: Option<usize>, delta: i32) -> Option<usize> {
    let indices: Box<dyn Iterator<Item = usize>> = match (from, delta >= 0) {
        (None, true) => Box::new(0..items.len()),
        (None, false) => Box::new((0..items.len()).rev()),
        (Some(from), true) => Box::new(from + 1..items.len()),
        (Some(from), false) => Box::new((0..from.min(items.len())).rev()),
    };
    indices.into_iter().find(|&i| items[i].is_selectable())
}

/// The menu card: rows with the keyboard selection (up, down, enter; Escape
/// closes through the modal stack). Selecting a row closes the top modal and
/// runs its action, so show it with [`show_popup_menu`].
#[derive(IntoElement)]
pub struct PopupMenu {
    items: Vec<MenuItem>,
    focus: Option<FocusHandle>,
}

pub fn popup_menu(items: Vec<MenuItem>) -> PopupMenu {
    PopupMenu { items, focus: None }
}

impl PopupMenu {
    /// Makes the card the focus target for the keyboard.
    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }
}

/// Runs row `index`: closes the menu first, so an action that opens a
/// dialog puts it above nothing.
fn activate(items: &[MenuItem], index: usize, window: &mut Window, cx: &mut App) {
    if let Some(MenuItem::Action { on_click, enabled: true, .. }) = items.get(index) {
        let on_click = on_click.clone();
        close_modal(window, cx);
        on_click(window, cx);
    }
}

impl RenderOnce for PopupMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let selected = window.use_keyed_state(ElementId::from("popup-menu-selected"), cx, |_, _| None::<usize>);
        let current = *selected.read(cx);
        let items: Rc<[MenuItem]> = self.items.into();

        let rows = items.iter().enumerate().map(|(i, item)| match item {
            MenuItem::Divider => div()
                .h(px(DIVIDER_HEIGHT))
                .flex()
                .items_center()
                .child(div().w_full().h(px(1.0)).bg(DIVIDER.hsla()))
                .into_any_element(),
            MenuItem::Action { label, icon, shortcut, enabled, .. } => {
                let enabled = *enabled;
                let active = enabled && current == Some(i);
                let label_color = if enabled { p.primary_text() } else { p.muted() };
                let shortcut_color = if enabled { p.text } else { p.muted() };
                let hover_state = selected.clone();
                let click_items = items.clone();
                div()
                    .id(("popup-menu-row", i))
                    .h(px(ROW_HEIGHT))
                    .mx(px(4.0))
                    .pl(px(20.0))
                    .pr(px(16.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .rounded(px(4.0))
                    .when(active, |d| d.bg(HIGHLIGHT.hsla()))
                    .when(enabled, |d| d.cursor_pointer())
                    .on_hover(move |hovered, _, cx| {
                        if !enabled {
                            return;
                        }
                        hover_state.update(cx, |s, cx| {
                            let next = if *hovered {
                                Some(i)
                            } else if *s == Some(i) {
                                None
                            } else {
                                *s
                            };
                            if *s != next {
                                *s = next;
                                cx.notify();
                            }
                        });
                    })
                    .on_click(move |_, window, cx| activate(&click_items, i, window, cx))
                    .when_some(*icon, |d, icon| {
                        d.child(svg().path(icon).size(px(14.0)).flex_shrink_0().mr(px(8.0)).text_color(label_color.hsla()))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(13.0))
                            .text_color(label_color.hsla())
                            .child(label.clone()),
                    )
                    .when_some(*shortcut, |d, shortcut| {
                        d.child(div().ml(px(32.0)).text_size(px(12.0)).text_color(shortcut_color.hsla()).child(shortcut))
                    })
                    .into_any_element()
            }
        });

        let key_state = selected.clone();
        let key_items = items.clone();
        div()
            .id("popup-menu")
            .when_some(self.focus.as_ref(), |d, focus| d.track_focus(focus))
            .min_w(px(260.0))
            .max_w(px(400.0))
            .py(px(4.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(8.0))
            .bg(BACKGROUND.hsla())
            .border_1()
            .border_color(BORDER.hsla())
            .shadow(vec![BoxShadow {
                // elevation 12, shadowColor black
                color: Rgba8 { r: 0, g: 0, b: 0, a: 0x66 }.hsla(),
                offset: point(px(0.0), px(6.0)),
                blur_radius: px(12.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            // Clicks on the card never reach the barrier behind it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                let current = *key_state.read(cx);
                match e.keystroke.key.as_str() {
                    key @ ("down" | "up") => {
                        let delta = if key == "down" { 1 } else { -1 };
                        if let Some(next) = next_enabled(&key_items, current, delta) {
                            key_state.update(cx, |s, cx| {
                                *s = Some(next);
                                cx.notify();
                            });
                        }
                        cx.stop_propagation();
                    }
                    "enter" => {
                        if let Some(i) = current {
                            activate(&key_items, i, window, cx);
                        }
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            })
            .children(rows)
    }
}

/// The modal that places the menu card at the pointer.
struct MenuHost {
    position: Point<Pixels>,
    items: Vec<MenuItem>,
    focus: FocusHandle,
}

impl Render for MenuHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        anchored()
            .position(self.position)
            .snap_to_window_with_margin(px(8.0))
            .child(popup_menu(self.items.clone()).track_focus(&self.focus))
    }
}

/// Shows a menu with its top-left corner at `position` (window coordinates),
/// focused for the keyboard. A click outside or Escape closes it.
pub fn show_popup_menu(window: &mut Window, cx: &mut App, position: Point<Pixels>, items: Vec<MenuItem>) {
    let focus = cx.focus_handle();
    let host: AnyView = cx.new(|_| MenuHost { position, items, focus: focus.clone() }).into();
    open_clear_modal(window, cx, host, focus);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(enabled: bool) -> MenuItem {
        MenuItem::Action { label: "x".into(), icon: None, shortcut: None, enabled, on_click: Rc::new(|_, _| {}) }
    }

    // palette_menu_test.dart: Open (enabled), divider, Rename (disabled).
    fn dart_items() -> Vec<MenuItem> {
        vec![action(true), MenuItem::Divider, action(false)]
    }

    #[test]
    fn arrow_down_from_nothing_selects_the_first_enabled_row() {
        assert_eq!(next_enabled(&dart_items(), None, 1), Some(0));
    }

    #[test]
    fn disabled_rows_and_dividers_are_skipped() {
        assert_eq!(next_enabled(&dart_items(), Some(0), 1), None);
        let items = vec![action(true), MenuItem::Divider, action(false), action(true)];
        assert_eq!(next_enabled(&items, Some(0), 1), Some(3));
        assert_eq!(next_enabled(&items, Some(3), -1), Some(0));
    }

    #[test]
    fn arrow_up_from_nothing_selects_the_last_enabled_row() {
        let items = vec![action(true), action(true), action(false)];
        assert_eq!(next_enabled(&items, None, -1), Some(1));
    }

    #[test]
    fn nothing_enabled_selects_nothing() {
        assert_eq!(next_enabled(&[action(false), MenuItem::Divider], None, 1), None);
        assert_eq!(next_enabled(&[], None, -1), None);
    }

    #[test]
    fn selection_stops_at_the_ends() {
        let items = vec![action(true), action(true)];
        assert_eq!(next_enabled(&items, Some(1), 1), None);
        assert_eq!(next_enabled(&items, Some(0), -1), None);
    }
}
