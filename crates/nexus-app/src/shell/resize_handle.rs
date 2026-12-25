//! The drag handle between a sidebar and the page
//! (`sidebar_resize_handle.dart`): a thin accent line while hovered or
//! dragged, nothing while it is left alone. Dart shows three grip dots then,
//! and a bar as wide as the handle (owner, 2026-12-26).

use std::time::{Duration, Instant};

use gpui::{
    Context, Div, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};

use crate::shell::root::Root;
use crate::theme::palette::{AppPalette, Rgba8};

/// `SidebarResizeHandle.width`.
pub const HANDLE_WIDTH: f32 = 5.0;
/// The line in the middle of a handle. What the pointer catches stays
/// [`HANDLE_WIDTH`].
pub const LINE_WIDTH: f32 = 2.0;

/// The space around the panels: at the window's edges, between them (the
/// handle), and above and below the title bar's switcher. All the same
/// (owner, 2026-12-25; Dart has 3 at the edges and 8 under the switcher).
pub const PANEL_GAP: f32 = HANDLE_WIDTH;
/// How long the pointer rests on the handle before the line shows, so
/// a pointer that only crosses the handle does not make it flash.
pub const LINE_DELAY: Duration = Duration::from_millis(100);

/// What a handle draws from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandleState {
    /// When the pointer came to rest on the handle; `None` while it is elsewhere.
    pub hovered_since: Option<Instant>,
    pub dragging: bool,
}

/// Whether the line is drawn: at once while dragging, after [`LINE_DELAY`]
/// of hover otherwise.
pub fn line_visible(state: &HandleState, now: Instant) -> bool {
    state.dragging || state.hovered_since.is_some_and(|since| now.saturating_duration_since(since) >= LINE_DELAY)
}

/// The place of the line in a handle, which is `relative`: its middle.
pub fn handle_line() -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px((HANDLE_WIDTH - LINE_WIDTH) / 2.0))
        .w(px(LINE_WIDTH))
        .rounded(px(LINE_WIDTH / 2.0))
}

/// The colour of the line.
pub fn line_color(p: &AppPalette) -> Rgba8 {
    p.primary.with_alpha(0.5)
}

/// The handle between the left sidebar and the page: drag to resize,
/// double-click to toggle the compact width.
pub fn render_resize_handle(state: &HandleState, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let line = line_visible(state, Instant::now());
    div()
        .debug_selector(|| "resize-handle".to_string())
        .id("resize-handle")
        .w(px(HANDLE_WIDTH))
        .h_full()
        .flex_shrink_0()
        .relative()
        .cursor_col_resize()
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.on_handle_hover(*hovered, cx)))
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
        // As tall as the page, which keeps a gap below it.
        .when(line, |d| {
            d.child(
                handle_line().debug_selector(|| "resize-line".to_string()).bottom(px(PANEL_GAP)).bg(line_color(p).hsla()),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn the_line_waits_100_ms_of_hover() {
        let start = Instant::now();
        let state = HandleState { hovered_since: Some(start), dragging: false };
        assert!(!line_visible(&state, start));
        assert!(!line_visible(&state, at(start, 99)));
        assert!(line_visible(&state, at(start, 100)));
        assert!(line_visible(&state, at(start, 5000)));
        assert_eq!(LINE_DELAY, Duration::from_millis(100));
        assert_eq!(HANDLE_WIDTH, 5.0);
    }

    #[test]
    fn the_line_shows_at_once_while_dragging() {
        let start = Instant::now();
        assert!(line_visible(&HandleState { hovered_since: None, dragging: true }, start));
        assert!(line_visible(&HandleState { hovered_since: Some(start), dragging: true }, start));
    }

    #[test]
    fn leaving_before_the_delay_shows_nothing() {
        // The pointer only crossed the handle: by the time the delay is over
        // it is no longer hovered.
        let start = Instant::now();
        let crossed = HandleState { hovered_since: None, dragging: false };
        assert!(!line_visible(&crossed, at(start, 100)));
        // Coming back starts the wait again.
        let back = HandleState { hovered_since: Some(at(start, 80)), dragging: false };
        assert!(!line_visible(&back, at(start, 120)));
        assert!(line_visible(&back, at(start, 180)));
    }
}
