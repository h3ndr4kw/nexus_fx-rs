//! The drag handle between a sidebar and the page
//! (`sidebar_resize_handle.dart`): three grip dots while idle, a rounded
//! accent bar while hovered or dragged.

use std::time::{Duration, Instant};

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};

use crate::shell::root::Root;
use crate::theme::palette::AppPalette;

/// `SidebarResizeHandle.width`.
pub const HANDLE_WIDTH: f32 = 5.0;

/// The space around the panels: at the window's edges, between them (the
/// handle), and above and below the title bar's switcher. All the same
/// (owner, 2026-12-25; Dart has 3 at the edges and 8 under the switcher).
pub const PANEL_GAP: f32 = HANDLE_WIDTH;
/// How long the pointer rests on the handle before the accent bar shows, so
/// a pointer that only crosses the handle does not make it flash.
pub const BAR_DELAY: Duration = Duration::from_millis(100);
/// The grip dots go after this long without pointer movement.
pub const DOTS_IDLE: Duration = Duration::from_secs(3);

/// What a handle draws from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandleState {
    /// When the pointer came to rest on the handle; `None` while it is elsewhere.
    pub hovered_since: Option<Instant>,
    pub dragging: bool,
    /// [`DotsState::visible`].
    pub dots: bool,
}

/// Whether the accent bar is drawn: at once while dragging, after
/// [`BAR_DELAY`] of hover otherwise.
pub fn bar_visible(state: &HandleState, now: Instant) -> bool {
    state.dragging || state.hovered_since.is_some_and(|since| now.saturating_duration_since(since) >= BAR_DELAY)
}

/// Whether the grip dots are drawn: the accent bar replaces them.
pub fn dots_drawn(state: &HandleState, now: Instant) -> bool {
    state.dots && !bar_visible(state, now)
}

/// When the grip dots are visible (Dart `SashDotsController`): they appear
/// when the mouse moves, go after three idle seconds, and stay away while
/// the user works in the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DotsState {
    shown: bool,
    main_selected: bool,
}

impl DotsState {
    pub fn visible(&self) -> bool {
        self.shown && !self.main_selected
    }

    /// The mouse moved somewhere in the window. `true` when the idle timer
    /// has to start again.
    pub fn pointer_moved(&mut self) -> bool {
        if self.main_selected {
            return false;
        }
        self.shown = true;
        true
    }

    /// The mouse moved over, or pressed, a sidebar or a handle. `true`: the
    /// idle timer starts again.
    pub fn sidebar_pointer(&mut self) -> bool {
        self.main_selected = false;
        self.shown = true;
        true
    }

    /// The user clicked into the page between the sidebars.
    pub fn select_main(&mut self) {
        self.main_selected = true;
        self.shown = false;
    }

    /// The idle timer ran out; the dots stay while a handle is `busy`
    /// (hovered or dragged).
    pub fn idle(&mut self, busy: bool) {
        if !busy {
            self.shown = false;
        }
    }

    /// No handle is on screen any more.
    pub fn reset(&mut self) {
        *self = DotsState::default();
    }
}

/// The handle between the left sidebar and the page: drag to resize,
/// double-click to toggle the compact width.
pub fn render_resize_handle(state: &HandleState, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let now = Instant::now();
    let bar = bar_visible(state, now);
    let dot_color = p.muted().with_alpha(0.6).hsla();
    let dot = move || div().size(px(3.0)).rounded_full().bg(dot_color);
    div()
        .debug_selector(|| "resize-handle".to_string())
        .id("resize-handle")
        .w(px(HANDLE_WIDTH))
        .h_full()
        .flex_shrink_0()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .cursor_col_resize()
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.on_handle_hover(*hovered, cx)))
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
        // The bar fills the whole handle, flush with the sidebar and the
        // page and as tall as they are, and its ends are fully rounded.
        .when(bar, |d| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom(px(PANEL_GAP))
                    .left_0()
                    .right_0()
                    .rounded(px(HANDLE_WIDTH / 2.0))
                    .bg(p.primary.with_alpha(0.5).hsla()),
            )
        })
        .when(dots_drawn(state, now), |d| d.child(div().flex().flex_col().gap(px(3.0)).child(dot()).child(dot()).child(dot())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn the_bar_waits_100_ms_of_hover() {
        let start = Instant::now();
        let state = HandleState { hovered_since: Some(start), dragging: false, dots: true };
        assert!(!bar_visible(&state, start));
        assert!(!bar_visible(&state, at(start, 99)));
        assert!(bar_visible(&state, at(start, 100)));
        assert!(bar_visible(&state, at(start, 5000)));
        assert_eq!(BAR_DELAY, Duration::from_millis(100));
        assert_eq!(HANDLE_WIDTH, 5.0);
    }

    #[test]
    fn the_bar_shows_at_once_while_dragging() {
        let start = Instant::now();
        assert!(bar_visible(&HandleState { hovered_since: None, dragging: true, dots: false }, start));
        assert!(bar_visible(&HandleState { hovered_since: Some(start), dragging: true, dots: false }, start));
    }

    #[test]
    fn leaving_before_the_delay_shows_nothing() {
        // The pointer only crossed the handle: by the time the delay is over
        // it is no longer hovered.
        let start = Instant::now();
        let crossed = HandleState { hovered_since: None, dragging: false, dots: true };
        assert!(!bar_visible(&crossed, at(start, 100)));
        // Coming back starts the wait again.
        let back = HandleState { hovered_since: Some(at(start, 80)), dragging: false, dots: true };
        assert!(!bar_visible(&back, at(start, 120)));
        assert!(bar_visible(&back, at(start, 180)));
    }

    #[test]
    fn the_bar_replaces_the_dots() {
        let start = Instant::now();
        let idle = HandleState { hovered_since: None, dragging: false, dots: true };
        assert!(dots_drawn(&idle, start));
        let hovered = HandleState { hovered_since: Some(start), dragging: false, dots: true };
        assert!(dots_drawn(&hovered, at(start, 50)), "still dots while the bar waits");
        assert!(!dots_drawn(&hovered, at(start, 100)));
        assert!(!dots_drawn(&HandleState { dots: false, ..idle }, start));
    }

    #[test]
    fn dots_hide_after_three_seconds_idle() {
        assert_eq!(DOTS_IDLE, Duration::from_secs(3));
        let mut dots = DotsState::default();
        assert!(!dots.visible());
        assert!(dots.pointer_moved(), "a move starts the idle timer");
        assert!(dots.visible());
        // The timer ran out while a handle was hovered or dragged: they stay.
        dots.idle(true);
        assert!(dots.visible());
        dots.idle(false);
        assert!(!dots.visible());
    }

    #[test]
    fn working_in_the_page_hides_the_dots() {
        let mut dots = DotsState::default();
        dots.pointer_moved();
        dots.select_main();
        assert!(!dots.visible());
        // Moving the mouse over the page does not bring them back, and
        // starts no timer.
        assert!(!dots.pointer_moved());
        assert!(!dots.visible());
        // Touching a sidebar or a handle does.
        assert!(dots.sidebar_pointer());
        assert!(dots.visible());
        // With no handle on screen there is nothing to show.
        dots.reset();
        assert_eq!(dots, DotsState::default());
    }
}
