//! Left sidebar: Nexus and File Explorer items, Settings at the bottom,
//! resizable by its sash (`main_screen.dart`).

use std::time::Duration;

use gpui::{
    Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, svg,
};

use crate::assets::IconName;
use crate::shell::root::{Page, Root};
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::{AppPalette, Rgba8};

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

/// How long the pointer rests on the Settings item before its tooltip
/// shows: sooner while the sidebar shows icons only.
pub fn settings_tooltip_delay(compact: bool) -> Duration {
    Duration::from_millis(if compact { 300 } else { 500 })
}

/// Width of the sash between the sidebar and the body.
pub const SASH_WIDTH: f32 = 5.0;

/// The sidebar card (`_buildSidebar` / `_buildSidebarItemTile`).
/// `focused` is the keyboard-focused item while the sidebar has focus.
pub fn render_sidebar(
    width: f32,
    current: Page,
    focused: Option<usize>,
    focus: &FocusHandle,
    p: &AppPalette,
    cx: &mut Context<Root>,
) -> impl IntoElement + use<> {
    let compact = is_compact(width);
    div()
        .debug_selector(|| "sidebar".to_string())
        .id("sidebar")
        .track_focus(focus)
        .w(px(width))
        .flex_shrink_0()
        .ml(px(3.0))
        .my(px(3.0))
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
        .child(nav_item(Some(Page::Nexus), "Nexus", IconName::Terminal, compact, current, focused == Some(0), p, cx))
        .child(nav_item(
            Some(Page::FileExplorer),
            "File Explorer",
            IconName::FolderOpen,
            compact,
            current,
            focused == Some(1),
            p,
            cx,
        ))
        .child(div().flex_1())
        // Settings lives at the bottom. It is not part of the Up/Down item
        // list; Alt+4 opens it too.
        .child(nav_item(None, "Settings", IconName::SettingsOutlined, compact, current, false, p, cx))
        .child(div().h(px(8.0)).flex_none())
}

/// One sidebar item. `page` is the page it selects; `None` is the Settings
/// item, which toggles the Settings page and always has a tooltip.
#[allow(clippy::too_many_arguments)]
fn nav_item(
    page: Option<Page>,
    label: &'static str,
    icon: IconName,
    compact: bool,
    current: Page,
    focused: bool,
    p: &AppPalette,
    cx: &mut Context<Root>,
) -> impl IntoElement + use<> {
    let selected = current == page.unwrap_or(Page::Settings);
    let fg = if selected { p.primary } else { p.text };
    let look = nav_item_look(selected, false, focused, p);
    let hovered = nav_item_look(selected, true, focused, p);
    let selector = if page.is_none() { "sidebar-settings" } else { label };
    let item = div()
        .debug_selector(move || selector.to_string())
        .id(label)
        .h(px(36.0))
        .flex_none()
        .mx(px(if compact { 6.0 } else { 8.0 }))
        .my(px(2.0))
        .px(px(if compact { 0.0 } else { 11.0 }))
        .py(px(7.0))
        .flex()
        .flex_row()
        .items_center()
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
            cx.listener(move |this, _: &MouseDownEvent, _, cx| match page {
                Some(page) => this.select_page(page, cx),
                None => this.toggle_settings(cx),
            }),
        )
        .when(compact || page.is_none(), |d| d.tooltip(dart_tooltip(label)).tooltip_show_delay(settings_tooltip_delay(compact)));
    if compact {
        item.justify_center().child(svg().path(icon.path()).size(px(18.0)).text_color(fg.hsla()))
    } else {
        let label_color = if selected { p.primary } else { p.primary_text() };
        item.gap(px(10.0))
            .child(svg().path(icon.path()).size(px(16.0)).flex_shrink_0().text_color(fg.hsla()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(12.0))
                    .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .text_color(label_color.hsla())
                    .child(label),
            )
    }
}

/// The resize sash (`_buildResizeHandle`): 5 px, a 1 px accent line and
/// accent dots while hovered or dragged; muted dots for 3 s after the
/// pointer touches the sidebar.
pub fn render_sash(dragging: bool, show_dots: bool, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let accent = p.primary;
    let idle_dot = if show_dots { p.muted().with_alpha(0.6) } else { Rgba8 { a: 0, ..accent } };
    let dot_color = if dragging { accent } else { idle_dot };
    let line_color = if dragging { accent.with_alpha(0.5) } else { Rgba8 { a: 0, ..accent } };
    let dot = move || {
        div()
            .size(px(3.0))
            .rounded_full()
            .bg(dot_color.hsla())
            .group_hover("sash", move |s| s.bg(accent.hsla()))
    };
    div()
        .id("sidebar-sash")
        .group("sash")
        .w(px(SASH_WIDTH))
        .h_full()
        .flex_shrink_0()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .cursor_col_resize()
        .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| this.on_sidebar_pointer(cx)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, _, cx| {
                if e.click_count == 2 {
                    this.sash_double_click(cx);
                } else {
                    this.start_sash_drag(f32::from(e.position.x), cx);
                }
            }),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(2.0))
                .w(px(1.0))
                .bg(line_color.hsla())
                .group_hover("sash", move |s| s.bg(accent.with_alpha(0.5).hsla())),
        )
        .child(div().flex().flex_col().gap(px(3.0)).child(dot()).child(dot()).child(dot()))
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
        let clear = Rgba8 { a: 0, ..p.primary };
        // `_buildSidebarItemTile`: selected, then hovered, then focused.
        let idle = nav_item_look(false, false, false, p);
        assert_eq!(idle.fill, None);
        assert_eq!(idle.border.a, 0, "a border in every state, drawn or not");
        let _ = clear;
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

    #[test]
    fn the_settings_tooltip_waits_longer_when_the_label_is_visible() {
        assert_eq!(settings_tooltip_delay(true), Duration::from_millis(300));
        assert_eq!(settings_tooltip_delay(false), Duration::from_millis(500));
    }

    #[test]
    fn sash_double_click_toggles_compact_and_default() {
        assert_eq!(double_click_width(50.0), DEFAULT_WIDTH);
        assert_eq!(double_click_width(60.0), DEFAULT_WIDTH);
        assert_eq!(double_click_width(61.0), MIN_COMPACT_WIDTH);
        assert_eq!(double_click_width(300.0), MIN_COMPACT_WIDTH);
    }
}
