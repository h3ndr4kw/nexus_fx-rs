//! Left sidebar: `Sessions` and the groups under it (File Explorer and Settings are in the
//! title bar), resizable by its sash (`main_screen.dart`).

use std::time::Duration;

use gpui::{
    AnyElement, Context, FocusHandle, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, ScrollHandle, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, svg,
};

use crate::assets::IconName;
use crate::shell::resize_handle::PANEL_GAP;
use crate::shell::root::{Page, Root};
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::scroll_list::scroll_list;

// `_MainScreenState` constants.
pub const MIN_COMPACT_WIDTH: f32 = 50.0;
pub const MIN_EXPANDED_WIDTH: f32 = 110.0;
pub const MAX_WIDTH: f32 = 350.0;
pub const DEFAULT_WIDTH: f32 = 170.0;
/// A dragged width below this snaps to compact (`onHorizontalDragUpdate`).
const SNAP_TO_COMPACT_BELOW: f32 = 85.0;
/// At or below this the sidebar shows icons only (`_buildSidebar`).
const COMPACT_AT_OR_BELOW: f32 = 70.0;

/// The width a sash drag lands on: compact below 85, else 110..=350.
pub fn clamp_sidebar_width(w: f32) -> f32 {
    if w < SNAP_TO_COMPACT_BELOW { MIN_COMPACT_WIDTH } else { w.clamp(MIN_EXPANDED_WIDTH, MAX_WIDTH) }
}

pub fn is_compact(w: f32) -> bool {
    w <= COMPACT_AT_OR_BELOW
}

/// The saved `left_sidebar_width` when it lies in 50..=350, else 170
/// (`initState`).
pub fn initial_width(saved: f64) -> f32 {
    let saved = saved as f32;
    if (MIN_COMPACT_WIDTH..=MAX_WIDTH).contains(&saved) { saved } else { DEFAULT_WIDTH }
}

/// Sash double-click: near-compact (<= 60) opens to 170, otherwise compact.
pub fn double_click_width(w: f32) -> f32 {
    if w <= MIN_COMPACT_WIDTH + 10.0 { DEFAULT_WIDTH } else { MIN_COMPACT_WIDTH }
}

/// Fill and border of a sidebar item (`_buildSidebarItemTile`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavItemLook {
    pub fill: Option<Rgba8>,
    /// Every state has a 1 px border, drawn or transparent, so the label
    /// never shifts between states.
    pub border: Rgba8,
}

/// Selected wins over hovered, hovered over keyboard focus.
pub fn nav_item_look(selected: bool, hovered: bool, focused: bool, p: &AppPalette) -> NavItemLook {
    if selected {
        NavItemLook { fill: Some(p.primary.with_alpha(0.15)), border: p.primary.with_alpha(0.4) }
    } else if hovered {
        // The pill a hovered tab shows.
        NavItemLook { fill: Some(p.text.with_alpha(0.06)), border: p.text.with_alpha(0.08) }
    } else if focused {
        NavItemLook { fill: Some(p.surface.with_alpha(0.4)), border: p.primary.with_alpha(0.2) }
    } else {
        NavItemLook { fill: None, border: Rgba8 { a: 0, ..p.primary } }
    }
}

/// The colour of the `Sessions` line and its `+`: a quiet heading, about
/// #696A6D on the default theme (owner, 2026-12-25). On purpose fainter than
/// `AppPalette::dim_text` goes.
pub fn heading_color(p: &AppPalette) -> Rgba8 {
    p.text.with_alpha(0.62)
}

const SESSIONS: &str = "Sessions";

/// How long the pointer rests on an icon-only item before its name shows.
const TOOLTIP_DELAY: Duration = Duration::from_millis(300);

/// The sidebar card (`_buildSidebar` / `_buildSidebarItemTile`).
/// `focused` is the keyboard-focused item while the sidebar has focus.
/// `terminal_selected`: the Terminal page with every tab is shown, which the
/// compact sidebar's item is lit for.
/// `scroll` is how far the groups are scrolled; `agents`: the Agents panel,
/// at the bottom.
#[allow(clippy::too_many_arguments)]
pub fn render_sidebar(
    width: f32,
    terminal_selected: bool,
    focused: Option<usize>,
    focus: &FocusHandle,
    p: &AppPalette,
    groups: Option<crate::groups::sidebar::GroupSection>,
    scroll: &ScrollHandle,
    agents: Option<AnyElement>,
    cx: &mut Context<Root>,
) -> impl IntoElement + use<> {
    let compact = is_compact(width);
    let (buttons, search, groups) = match groups {
        Some(g) => (g.buttons, g.search, Some(g.body)),
        None => (None, None, None),
    };
    div()
        .debug_selector(|| "sidebar".to_string())
        .id("sidebar")
        .track_focus(focus)
        .w(px(width))
        .flex_shrink_0()
        .ml(px(PANEL_GAP))
        .mb(px(PANEL_GAP))
        .flex()
        .flex_col()
        .pt(px(8.0))
        .rounded(px(8.0))
        .overflow_hidden()
        .bg(p.surface_secondary().hsla())
        .border_1()
        .border_color(p.input_border.with_alpha(0.6).hsla())
        .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| this.on_sidebar_pointer(cx)))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.on_sidebar_pointer(cx)))
        .child(if compact {
            compact_item(terminal_selected, focused == Some(0), p, cx).into_any_element()
        } else {
            sessions_heading(buttons, p).into_any_element()
        })
        // The session groups under it (2026-12-21 session groups
        // design §5): they scroll inside the sidebar when long.
        .children(search)
        .when_some(groups, |d, groups| d.child(scroll_list("sidebar-groups", scroll).child(groups)))
        .when_some(agents, |d, agents| d.child(div().flex_1()).child(agents))
        // The File Explorer is opened from the title bar; on its page there
        // is no sidebar (owner, 2026-12-21).
}

/// `Sessions` over the groups: a heading, not a button (owner, 2026-12-25).
/// Its magnifier and `+` (`buttons`) are, and end where the counts of the
/// groups end.
fn sessions_heading(buttons: Option<AnyElement>, p: &AppPalette) -> impl IntoElement + use<> {
    div()
        .debug_selector(|| "sessions-heading".to_string())
        .h(px(36.0))
        .flex_none()
        .mx(px(8.0))
        .my(px(2.0))
        .pl(px(12.0))
        .pr(px(4.0))
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(12.0))
                .text_color(heading_color(p).hsla())
                .child(SESSIONS),
        )
        .children(buttons)
}

/// The one item of the compact sidebar, which has no room for the groups:
/// it shows the Terminal page with every tab.
fn compact_item(selected: bool, focused: bool, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let fg = if selected { p.primary } else { p.text };
    let look = nav_item_look(selected, false, focused, p);
    let hovered = nav_item_look(selected, true, focused, p);
    div()
        .debug_selector(|| "sidebar-compact-item".to_string())
        .id("sidebar-compact-item")
        .h(px(36.0))
        .flex_none()
        .mx(px(6.0))
        .my(px(2.0))
        .py(px(7.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(look.border.hsla())
        .when_some(look.fill, |d, fill| d.bg(fill.hsla()))
        .hover(move |s| {
            let s = s.border_color(hovered.border.hsla());
            match hovered.fill {
                Some(fill) => s.bg(fill.hsla()),
                None => s,
            }
        })
        // Activates on pointer-down, as Dart's `onTapDown`.
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.select_page(Page::Nexus, cx);
                this.show_every_tab(cx);
            }),
        )
        .tooltip(dart_tooltip(SESSIONS))
        .tooltip_show_delay(TOOLTIP_DELAY)
        .child(svg().path(IconName::Terminal.path()).size(px(18.0)).text_color(fg.hsla()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_width_clamps_to_dart_bounds() {
        // main_screen.dart onHorizontalDragUpdate: below 85 snaps to the
        // compact 50, otherwise clamp(110, 350).
        assert_eq!(clamp_sidebar_width(-20.0), 50.0);
        assert_eq!(clamp_sidebar_width(84.9), 50.0);
        assert_eq!(clamp_sidebar_width(85.0), 110.0);
        assert_eq!(clamp_sidebar_width(200.0), 200.0);
        assert_eq!(clamp_sidebar_width(351.0), 350.0);
    }

    #[test]
    fn compact_mode_below_dart_threshold() {
        // _buildSidebar: isCompact = _sidebarWidth <= 70.
        assert!(is_compact(50.0));
        assert!(is_compact(70.0));
        assert!(!is_compact(70.5));
        assert!(!is_compact(DEFAULT_WIDTH));
    }

    #[test]
    fn saved_width_is_used_only_inside_dart_bounds() {
        assert_eq!(initial_width(60.0), 60.0);
        assert_eq!(initial_width(350.0), 350.0);
        assert_eq!(initial_width(49.0), DEFAULT_WIDTH);
        assert_eq!(initial_width(351.0), DEFAULT_WIDTH);
    }

    #[test]
    fn nav_item_looks_follow_dart() {
        use crate::theme::palette::palette;
        use nexus_core::settings::AppTheme;
        let p = palette(AppTheme::Dracula);
        // `_buildSidebarItemTile`: selected, then hovered, then focused.
        let idle = nav_item_look(false, false, false, p);
        assert_eq!(idle.fill, None);
        assert_eq!(idle.border.a, 0, "a border in every state, drawn or not");
        let hovered = nav_item_look(false, true, false, p);
        assert_eq!((hovered.fill, hovered.border), (Some(p.text.with_alpha(0.06)), p.text.with_alpha(0.08)));
        let focused = nav_item_look(false, false, true, p);
        assert_eq!((focused.fill, focused.border), (Some(p.surface.with_alpha(0.4)), p.primary.with_alpha(0.2)));
        let selected = (Some(p.primary.with_alpha(0.15)), p.primary.with_alpha(0.4));
        for (hovered, focused) in [(false, false), (true, false), (false, true), (true, true)] {
            let look = nav_item_look(true, hovered, focused, p);
            assert_eq!((look.fill, look.border), selected);
        }
        // Hover wins over keyboard focus.
        assert_eq!(nav_item_look(false, true, true, p), hovered);
    }

    // The owner, 2026-12-25: the grey of a heading they gave as the reference.
    #[test]
    fn the_sessions_line_is_the_reference_grey_on_the_default_theme() {
        use crate::theme::palette::{Cf, palette};
        use nexus_core::settings::AppTheme;
        let p = palette(AppTheme::Antigravity);
        let drawn = Cf::from(heading_color(p)).over(p.surface_secondary().into()).to_rgba8();
        for (got, want) in [(drawn.r, 0x69), (drawn.g, 0x6A), (drawn.b, 0x6D)] {
            assert!(u8::abs_diff(got, want) <= 5, "{drawn:?}");
        }
    }

    #[test]
    fn sash_double_click_toggles_compact_and_default() {
        assert_eq!(double_click_width(50.0), DEFAULT_WIDTH);
        assert_eq!(double_click_width(60.0), DEFAULT_WIDTH);
        assert_eq!(double_click_width(61.0), MIN_COMPACT_WIDTH);
        assert_eq!(double_click_width(300.0), MIN_COMPACT_WIDTH);
    }
}
