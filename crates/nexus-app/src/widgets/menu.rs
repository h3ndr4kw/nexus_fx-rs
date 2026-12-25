//! Right-click popup menus (`palette_widgets.dart` `showPaletteMenu`,
//! `PaletteMenuItem`, `PaletteMenuDivider`): a flat card with a thin border,
//! plain rows with right-aligned shortcuts, no animation.

use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext, BoxShadow, Context, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Point, Render, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, anchored,
    div, point, prelude::FluentBuilder, px, svg,
};

use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::dialog::{close_modal, open_clear_modal, swallow_mouse_down};

const ROW_HEIGHT: f32 = 30.0;
const DIVIDER_HEIGHT: f32 = 9.0;

/// Colours of the menu card (`PaletteMenuColors`) and of its row ink.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuColors {
    pub background: Rgba8,
    pub border: Rgba8,
    pub divider: Rgba8,
    /// Drawn over the row under the pointer (Flutter's `hoverColor`).
    pub highlight: Rgba8,
    /// Drawn over the row chosen with the keyboard (Flutter's `focusColor`).
    pub focus: Rgba8,
}

/// Dark themes share one fixed card; a light theme uses its own surface,
/// since the rows' text follows the theme.
pub fn menu_colors(p: &AppPalette) -> MenuColors {
    let ink = if p.is_light { Rgba8::hex(0x000000) } else { Rgba8::WHITE };
    let (background, border, divider) = if p.is_light {
        (p.surface, p.border_subtle(), p.border_subtle())
    } else {
        (Rgba8::hex(0x22252C), Rgba8::hex(0x3A3E47), Rgba8::hex(0x33363E))
    };
    MenuColors { background, border, divider, highlight: ink.with_alpha(0.04), focus: ink.with_alpha(0.12) }
}

/// Label (and icon) colour, then shortcut colour, of a row.
pub fn row_colors(enabled: bool, danger: bool, p: &AppPalette) -> (Rgba8, Rgba8) {
    match (enabled, danger) {
        (false, _) => (p.muted(), p.muted()),
        (true, true) => (p.error, p.text),
        (true, false) => (p.primary_text(), p.text),
    }
}

#[derive(Clone)]
pub enum MenuItem {
    Action {
        label: SharedString,
        /// An asset path such as `IconName::Terminal.path()`.
        icon: Option<&'static str>,
        shortcut: Option<&'static str>,
        enabled: bool,
        /// A destructive action: label and icon in the error colour.
        danger: bool,
        on_click: MenuClickCallback,
    },
    Divider,
}

type MenuClickCallback = Rc<dyn Fn(&mut Window, &mut App)>;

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
        let colors = menu_colors(p);
        // The chosen row, and whether the keyboard chose it.
        let selected = window.use_keyed_state(ElementId::from("popup-menu-selected"), cx, |_, _| None::<(usize, bool)>);
        let current = *selected.read(cx);
        let items: Rc<[MenuItem]> = self.items.into();

        let rows = items.iter().enumerate().map(|(i, item)| match item {
            MenuItem::Divider => div()
                .h(px(DIVIDER_HEIGHT))
                .flex()
                .items_center()
                .child(div().w_full().h(px(1.0)).bg(colors.divider.hsla()))
                .into_any_element(),
            MenuItem::Action { label, icon, shortcut, enabled, danger, .. } => {
                let enabled = *enabled;
                let ink = match current {
                    Some((row, by_keyboard)) if enabled && row == i => Some(if by_keyboard { colors.focus } else { colors.highlight }),
                    _ => None,
                };
                let (label_color, shortcut_color) = row_colors(enabled, *danger, p);
                let hover_state = selected.clone();
                let click_items = items.clone();
                // `PaletteMenuItem`: the ink runs across the whole card.
                div()
                    .debug_selector(move || format!("popup-menu-row-{i}"))
                    .id(("popup-menu-row", i))
                    .h(px(ROW_HEIGHT))
                    .pl(px(24.0))
                    .pr(px(20.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .when_some(ink, |d, ink| d.bg(ink.hsla()))
                    .when(enabled, |d| d.cursor_pointer())
                    .on_hover(move |hovered, _, cx| {
                        if !enabled {
                            return;
                        }
                        hover_state.update(cx, |s, cx| {
                            let next = if *hovered {
                                Some((i, false))
                            } else if s.map(|(row, _)| row) == Some(i) {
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
                        d.child(
                            div()
                                .debug_selector(move || format!("popup-menu-shortcut-{i}"))
                                .ml(px(32.0))
                                .flex_none()
                                .text_size(px(12.0))
                                .text_color(shortcut_color.hsla())
                                .child(shortcut),
                        )
                    })
                    .into_any_element()
            }
        });

        let key_state = selected.clone();
        let key_items = items.clone();
        swallow_mouse_down(div().debug_selector(|| "popup-menu".to_string()).id("popup-menu"))
            .when_some(self.focus.as_ref(), |d, focus| d.track_focus(focus))
            .min_w(px(260.0))
            .max_w(px(400.0))
            .py(px(4.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(8.0))
            .bg(colors.background.hsla())
            .border_1()
            .border_color(colors.border.hsla())
            .shadow(vec![BoxShadow {
                // elevation 12, shadowColor black
                color: Rgba8 { r: 0, g: 0, b: 0, a: 0x66 }.hsla(),
                offset: point(px(0.0), px(6.0)),
                blur_radius: px(12.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                let current = key_state.read(cx).map(|(row, _)| row);
                match e.keystroke.key.as_str() {
                    key @ ("down" | "up") => {
                        let delta = if key == "down" { 1 } else { -1 };
                        if let Some(next) = next_enabled(&key_items, current, delta) {
                            key_state.update(cx, |s, cx| {
                                *s = Some((next, true));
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

/// Whether this modal is a menu of [`show_popup_menu`].
pub(crate) fn is_menu(modal: &AnyView) -> bool {
    modal.clone().downcast::<MenuHost>().is_ok()
}

/// Shows a menu with its top-left corner at `position` (window coordinates),
/// focused for the keyboard. A click outside or Escape closes it.
pub fn show_popup_menu(window: &mut Window, cx: &mut App, position: Point<Pixels>, items: Vec<MenuItem>) {
    let focus = cx.focus_handle();
    let host: AnyView = cx.new(|_| MenuHost { position, items, focus: focus.clone() }).into();
    open_clear_modal(window, cx, host, focus);
}

/// The labels of the menu on top, dividers as `---` (tests).
#[cfg(test)]
pub(crate) fn top_menu_labels(root: &gpui::Entity<crate::shell::root::Root>, cx: &mut gpui::VisualTestContext) -> Vec<String> {
    let Some(host) = crate::shell::root::test_support::top_modal::<MenuHost>(root, cx) else { return Vec::new() };
    host.read_with(cx, |h, _| {
        h.items
            .iter()
            .map(|i| match i {
                MenuItem::Action { label, .. } => label.to_string(),
                MenuItem::Divider => "---".to_string(),
            })
            .collect()
    })
}

/// The icon of the menu entry `label` on top (tests).
#[cfg(test)]
pub(crate) fn top_menu_icon(root: &gpui::Entity<crate::shell::root::Root>, label: &str, cx: &mut gpui::VisualTestContext) -> Option<&'static str> {
    let host = crate::shell::root::test_support::top_modal::<MenuHost>(root, cx)?;
    host.read_with(cx, |h, _| {
        h.items.iter().find_map(|i| match i {
            MenuItem::Action { label: l, icon, .. } if l.as_ref() == label => *icon,
            _ => None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;

    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nexus_core::settings::AppTheme;

    use crate::shell::root::test_support::{modal_count, root_window};
    use crate::theme::palette::palette;

    fn action(enabled: bool) -> MenuItem {
        MenuItem::Action { label: "x".into(), icon: None, shortcut: None, enabled, danger: false, on_click: Rc::new(|_, _| {}) }
    }

    #[test]
    fn light_themes_use_the_theme_surface_for_menus() {
        for theme in AppTheme::ALL {
            let p = palette(*theme);
            let c = menu_colors(p);
            if p.is_light {
                assert_eq!((c.background, c.border, c.divider), (p.surface, p.border_subtle(), p.border_subtle()), "{theme:?}");
                // Flutter's `hoverColor` and `focusColor` on a light theme.
                assert_eq!(c.highlight, Rgba8::hex(0x000000).with_alpha(0.04), "{theme:?}");
                assert_eq!(c.focus, Rgba8::hex(0x000000).with_alpha(0.12), "{theme:?}");
            } else {
                // Dark themes share one fixed card.
                assert_eq!(
                    (c.background, c.border, c.divider),
                    (Rgba8::hex(0x22252C), Rgba8::hex(0x3A3E47), Rgba8::hex(0x33363E)),
                    "{theme:?}"
                );
                assert_eq!(c.highlight, Rgba8::WHITE.with_alpha(0.04), "{theme:?}");
                assert_eq!(c.focus, Rgba8::WHITE.with_alpha(0.12), "{theme:?}");
            }
        }
    }

    #[test]
    fn a_danger_row_is_red_and_a_disabled_row_is_muted() {
        let p = palette(AppTheme::Dracula);
        // (label, shortcut)
        assert_eq!(row_colors(true, false, p), (p.primary_text(), p.text));
        assert_eq!(row_colors(true, true, p), (p.error, p.text));
        assert_eq!(row_colors(false, false, p), (p.muted(), p.muted()));
        assert_eq!(row_colors(false, true, p), (p.muted(), p.muted()));
    }

    type Picked = Rc<RefCell<Vec<&'static str>>>;

    // palette_menu_test.dart `openMenu`: Open (Enter), a divider, Rename (disabled).
    fn open_menu(cx: &mut VisualTestContext) -> Picked {
        let picked: Picked = Rc::default();
        let item = |name: &'static str, shortcut, enabled| {
            let picked = picked.clone();
            MenuItem::Action {
                label: name.into(),
                icon: None,
                shortcut,
                enabled,
                danger: false,
                on_click: Rc::new(move |_, _| picked.borrow_mut().push(name)),
            }
        };
        let items = vec![item("Open", Some("Enter"), true), MenuItem::Divider, item("Rename", None, false)];
        cx.update(|window, cx| show_popup_menu(window, cx, gpui::point(px(20.0), px(20.0)), items));
        cx.run_until_parked();
        picked
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn tapping_a_row_runs_it_and_a_disabled_row_ignores_taps(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let picked = open_menu(cx);
        click("popup-menu-row-2", cx);
        assert!(picked.borrow().is_empty());
        assert_eq!(modal_count(&root, cx), 1, "the menu stays open");
        click("popup-menu-row-0", cx);
        assert_eq!(*picked.borrow(), vec!["Open"]);
        assert_eq!(modal_count(&root, cx), 0);
    }

    #[gpui::test]
    fn keyboard_focus_then_enter_selects(cx: &mut TestAppContext) {
        let (_root, cx) = root_window(cx);
        let picked = open_menu(cx);
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert_eq!(*picked.borrow(), vec!["Open"]);
    }

    #[gpui::test]
    fn a_row_spans_the_card_and_the_shortcut_has_its_own_column(cx: &mut TestAppContext) {
        let (_root, cx) = root_window(cx);
        open_menu(cx);
        let card = cx.debug_bounds("popup-menu").expect("the card");
        let row = cx.debug_bounds("popup-menu-row-0").expect("the row");
        // The card's 1 px border is all that is left of the row.
        assert_eq!(f32::from(row.size.width), f32::from(card.size.width) - 2.0);
        assert_eq!(f32::from(row.size.height), 30.0);
        let shortcut = cx.debug_bounds("popup-menu-shortcut-0").expect("the shortcut");
        // 20 px of padding right of the shortcut.
        assert_eq!(f32::from(row.right() - shortcut.right()), 20.0);
        assert!(cx.debug_bounds("popup-menu-shortcut-2").is_none(), "no shortcut, no column");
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
