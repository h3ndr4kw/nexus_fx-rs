//! The list of groups in the sidebar as the window keeps it: how far it is
//! scrolled, and the search over it. The magnifier beside the `+` opens a
//! field; while it has text only what matches is listed (owner, 2026-12-25).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Pixels, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, point,
    prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{InputEvent, InputState};
use nexus_core::workspace::SessionId;

use crate::assets::IconName;
use crate::groups::model::{SidebarPick, TabFilter};
use crate::shell::root::Root;
use crate::shell::sidebar::heading_color;
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::AppPalette;
use crate::widgets::field::text_field;
use crate::widgets::scroll_list::scroll_into_view;

/// Space kept between the lit row and the edge of the list.
const LIT_MARGIN: f32 = 4.0;

/// What the lit row stands for: the pick, the tab filter and, when the tab
/// in front was picked, that tab.
type Lit = (SidebarPick, TabFilter, Option<SessionId>);

#[derive(Default)]
pub struct GroupList {
    pub scroll: ScrollHandle,
    /// The lit row as last drawn.
    revealed: Rc<RefCell<Option<Revealed>>>,
    search: Option<Search>,
}

/// The list moves for another lit row, and to keep the one it shows when it
/// gets shorter: the person can scroll away from it.
struct Revealed {
    lit: Lit,
    /// Whether the row was in view, and how high the list was then.
    seen: bool,
    height: Pixels,
}

struct Search {
    input: Entity<InputState>,
    _changes: Subscription,
}

/// The text looked for, never blank.
#[derive(Debug, PartialEq)]
pub struct Query(String);

impl Query {
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        (!text.is_empty()).then_some(Query(text))
    }

    /// Whether `text` holds it, in capitals or not.
    pub fn matches(&self, text: &str) -> bool {
        text.to_lowercase().contains(&self.0)
    }
}

impl GroupList {
    pub fn query(&self, cx: &App) -> Option<Query> {
        self.search.as_ref().and_then(|s| Query::new(&s.input.read(cx).value()))
    }

    /// Whether the keyboard is in the search field.
    pub fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.search.as_ref().is_some_and(|s| s.input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// For the lit rows of one frame.
    pub fn lit_mark(&self, pick: &SidebarPick, filter: &TabFilter, front: Option<SessionId>) -> LitMark {
        let front = front.filter(|_| *pick == SidebarPick::Tab);
        LitMark {
            scroll: self.scroll.clone(),
            revealed: self.revealed.clone(),
            lit: (pick.clone(), filter.clone(), front),
            drawn: Rc::default(),
        }
    }
}

/// Lies over a lit row and brings it into view when it was not lit before.
pub struct LitMark {
    scroll: ScrollHandle,
    revealed: Rc<RefCell<Option<Revealed>>>,
    lit: Lit,
    /// A tab in two groups is lit in both: the first one counts.
    drawn: Rc<Cell<bool>>,
}

impl LitMark {
    pub fn element(&self) -> impl IntoElement + use<> {
        let (scroll, revealed, lit, drawn) = (self.scroll.clone(), self.revealed.clone(), self.lit.clone(), self.drawn.clone());
        canvas(
            move |row, window, cx| {
                if drawn.replace(true) {
                    return;
                }
                let view = scroll.bounds();
                let reveal = match &*revealed.borrow() {
                    Some(last) if last.lit == lit => last.seen && last.height != view.size.height,
                    _ => true,
                };
                if reveal {
                    scroll_into_view(&scroll, row, LIT_MARGIN, window, cx);
                }
                let seen = reveal || (row.top() >= view.top() && row.bottom() <= view.bottom());
                *revealed.borrow_mut() = Some(Revealed { lit, seen, height: view.size.height });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// Opens the search with the keyboard in it, or closes it.
fn toggle_search(root: &mut Root, window: &mut Window, cx: &mut Context<Root>) {
    if root.group_list.search.is_some() {
        return close_search(root, window, cx);
    }
    let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
    let changes = cx.subscribe(&input, |root: &mut Root, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            root.group_list.scroll.set_offset(point(px(0.0), px(0.0)));
            cx.notify();
        }
    });
    window.focus(&input.read(cx).focus_handle(cx), cx);
    root.group_list.search = Some(Search { input, _changes: changes });
    cx.notify();
}

/// Every group is listed again, scrolled to the lit row; the terminal has
/// the keyboard back.
fn close_search(root: &mut Root, window: &mut Window, cx: &mut Context<Root>) {
    root.group_list.search = None;
    root.group_list.revealed.take();
    window.focus(&root.focus_handle().clone(), cx);
    root.nexus().clone().update(cx, |view, cx| view.focus_active(window, cx));
    cx.notify();
}

/// The magnifier in the `Sessions` heading.
pub fn search_button(root: &Root, p: &AppPalette, cx: &mut Context<Root>) -> AnyElement {
    let open = root.group_list.search.is_some();
    let hover = p.text.with_alpha(0.08);
    div()
        .id("group-search")
        .debug_selector(|| "group-search".into())
        .size(px(20.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .cursor_pointer()
        .when(open, |d| d.bg(hover.hsla()))
        .hover(move |s| s.bg(hover.hsla()))
        .tooltip(dart_tooltip(if open { "Close search (Esc)" } else { "Search groups and sessions" }))
        .tooltip_show_delay(Duration::from_millis(300))
        .child(svg().path(IconName::Search.path()).size(px(13.0)).text_color(heading_color(p).hsla()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                // The press would give the keyboard to the sidebar.
                window.prevent_default();
                toggle_search(this, window, cx)
            }),
        )
        .into_any_element()
}

/// The field under the heading; `None` while the search is closed.
pub fn search_field(root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    let search = root.group_list.search.as_ref()?;
    Some(
        div()
            .debug_selector(|| "group-search-field".into())
            .flex_none()
            .mx(px(8.0))
            .mb(px(6.0))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    close_search(this, window, cx);
                }
            }))
            .child(text_field(&search.input).compact().padding(2.5, 0.5).text_size(12.0))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_is_never_blank_and_does_not_mind_capitals() {
        assert_eq!(Query::new("   "), None);
        let q = Query::new(" WeB ").unwrap();
        assert!(q.matches("my web server") && q.matches("WEB-1"));
        assert!(!q.matches("we b"));
    }
}
