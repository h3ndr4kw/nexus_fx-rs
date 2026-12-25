//! A list that scrolls up and down in the room it has. A thin bar at its
//! right edge tells that there is more: it shows while the pointer is over
//! the list and for a moment after the list moved (owner, 2026-12-25).

use gpui::{
    AnyElement, App, Bounds, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, ScrollHandle,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::scroll::{Scrollbar, ScrollbarMode};

use crate::theme::Theme;

/// The strip at the right edge that belongs to the bar.
const TRACK_WIDTH: f32 = 10.0;
const THUMB_WIDTH: f32 = 4.0;
const THUMB_INSET: f32 = 3.0;

#[derive(IntoElement)]
pub struct ScrollList {
    id: &'static str,
    scroll: ScrollHandle,
    max_height: Option<f32>,
    rows: Vec<AnyElement>,
}

/// `scroll` is kept by the caller, who can move the list with it. The list
/// shrinks to the room its column has left.
pub fn scroll_list(id: &'static str, scroll: &ScrollHandle) -> ScrollList {
    ScrollList { id, scroll: scroll.clone(), max_height: None, rows: Vec::new() }
}

impl ScrollList {
    /// The height it scrolls from.
    pub fn max_height(mut self, height: f32) -> Self {
        self.max_height = Some(height);
        self
    }
}

impl ParentElement for ScrollList {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(elements);
    }
}

impl RenderOnce for ScrollList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ink = cx.global::<Theme>().palette().text;
        let id = ElementId::from(self.id);
        let over = window.use_keyed_state((id.clone(), "over"), cx, |_, _| false);
        let mode = if *over.read(cx) { ScrollbarMode::Always } else { ScrollbarMode::Scrolling };
        let bar = Scrollbar::vertical(&self.scroll).id((id.clone(), "bar")).mode(mode).styles(move |s| {
            s.track(|t| t.width(px(TRACK_WIDTH)))
                .thumb(|t| t.width(px(THUMB_WIDTH)).inset(px(THUMB_INSET)).radius(px(2.0)).bg(ink.with_alpha(0.22).hsla()))
                .thumb_hover(|t| t.bg(ink.with_alpha(0.4).hsla()))
                .thumb_active(|t| t.bg(ink.with_alpha(0.5).hsla()))
        });
        div()
            .id((id.clone(), "frame"))
            .relative()
            .flex_shrink_1()
            .min_h_0()
            .flex()
            .flex_col()
            .on_hover(move |now, _, cx| {
                over.update(cx, |over, cx| {
                    *over = *now;
                    cx.notify();
                })
            })
            .child(
                div()
                    .debug_selector(move || self.id.to_string())
                    .id(id)
                    .flex_shrink_1()
                    .min_h_0()
                    .when_some(self.max_height, |d, height| d.max_h(px(height)))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(self.rows),
            )
            .child(div().absolute().inset_0().child(bar))
    }
}

/// Moves what `scroll` scrolls so far that `at`, a place in it, is `margin`
/// inside its view; nothing when it is already. For a prepaint inside or
/// after the scrolled element, which has the new place in the next frame.
pub fn scroll_into_view(scroll: &ScrollHandle, at: Bounds<Pixels>, margin: f32, window: &mut Window, cx: &mut App) {
    let (view, margin) = (scroll.bounds(), px(margin));
    let mut offset = scroll.offset();
    if at.top() < view.top() + margin {
        offset.y += view.top() + margin - at.top();
    } else if at.bottom() > view.bottom() - margin {
        offset.y -= at.bottom() - (view.bottom() - margin);
    } else {
        return;
    }
    offset.y = offset.y.clamp(-scroll.max_offset().y, px(0.0));
    if offset != scroll.offset() {
        scroll.set_offset(offset);
        window.defer(cx, |window, _| window.refresh());
    }
}
