//! `FuzzySearchableDropdown` (`fuzzy_searchable_dropdown.dart`, commit
//! 313ba7f): a trigger box that opens a search overlay under (or over) it.
//! Arrows move the highlight and wrap, Enter picks, Escape or a click outside
//! closes; the picked item is reported after the overlay has closed.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    Anchor, AnyView, App, AppContext, Bounds, BoxShadow, Context, Entity, Focusable, FontWeight, HighlightStyle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    StyledText, Subscription, Window, anchored, canvas, div, point, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::assets::IconName;
use crate::theme::Theme;
use crate::theme::palette::Rgba8;
use crate::widgets::dialog::{Backdrop, ModalOptions, close_modal, open_modal_with, swallow_mouse_down};
use crate::widgets::fuzzy::{Ranked, rank, step};
use crate::widgets::key_focus::key_stop;

/// `maxHeight`.
const MAX_HEIGHT: f32 = 360.0;
const SEARCH_PLACEHOLDER: &str = "Type to search with fuzzy logic...";

/// Char positions to byte ranges of `text`, for the highlight runs.
fn byte_ranges(text: &str, positions: &[usize]) -> Vec<Range<usize>> {
    let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    positions
        .iter()
        .filter_map(|&p| {
            let start = *starts.get(p)?;
            let end = starts.get(p + 1).copied().unwrap_or(text.len());
            Some(start..end)
        })
        .collect()
}

/// Whether the overlay opens upward: `openUpward ?? (spaceBelow < maxHeight
/// && spaceAbove > spaceBelow)`, and the height it may use (16 px of margin,
/// 100..=360).
fn placement(top: f32, bottom: f32, viewport_height: f32) -> (bool, f32) {
    let below = viewport_height - bottom;
    let above = top;
    let up = below < MAX_HEIGHT && above > below;
    let available = (if up { above - 16.0 } else { below - 16.0 }).clamp(100.0, MAX_HEIGHT);
    (up, available)
}

/// The trigger. Build with [`FuzzyDropdown::new`] inside `cx.new`.
type SelectCallback<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;
type PickCallback = Rc<dyn Fn(usize, &mut Window, &mut App)>;

pub struct FuzzyDropdown<T: Clone + 'static> {
    items: Rc<Vec<T>>,
    label: fn(&T) -> String,
    selected: Option<usize>,
    on_select: SelectCallback<T>,
    hint: SharedString,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl<T: Clone + 'static> FuzzyDropdown<T> {
    /// `selected` indexes `items`; `on_select` runs after the overlay closed,
    /// once the trigger already shows the pick.
    pub fn new(
        items: Vec<T>,
        label: fn(&T) -> String,
        selected: Option<usize>,
        on_select: impl Fn(&T, &mut Window, &mut App) + 'static,
    ) -> Self {
        FuzzyDropdown {
            items: Rc::new(items),
            label,
            selected,
            on_select: Rc::new(on_select),
            hint: "Select an item...".into(),
            bounds: Rc::default(),
        }
    }

    /// `hintText` (it can depend on the items).
    pub fn set_hint(&mut self, hint: impl Into<SharedString>) {
        self.hint = hint.into();
    }

    /// What the box shows: the label of the selected item.
    pub(crate) fn current_label(&self) -> Option<String> {
        self.selected.and_then(|i| self.items.get(i)).map(self.label)
    }

    /// Other items to pick from, and which of them is selected. A list
    /// that is open keeps the items it was opened with.
    pub fn set_items(&mut self, items: Vec<T>, selected: Option<usize>, cx: &mut Context<Self>) {
        self.items = Rc::new(items);
        self.selected = selected;
        cx.notify();
    }

    /// The labels of the items, in order (tests).
    #[cfg(test)]
    pub(crate) fn labels(&self) -> Vec<String> {
        self.items.iter().map(self.label).collect()
    }

    /// The selection after the parent applied a pick (or any other change).
    pub fn set_selected(&mut self, selected: Option<usize>, cx: &mut Context<Self>) {
        self.selected = selected;
        cx.notify();
    }

    pub(crate) fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bounds = self.bounds.get();
        let (up, available) = placement(
            bounds.top().into(),
            bounds.bottom().into(),
            window.viewport_size().height.into(),
        );
        let labels: Vec<String> = self.items.iter().map(self.label).collect();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(SEARCH_PLACEHOLDER));
        let focus = input.read(cx).focus_handle(cx);
        let items = self.items.clone();
        let on_select = self.on_select.clone();
        let selected = self.selected;
        let this = cx.entity().downgrade();
        let overlay = cx.new(|cx| {
            let subscription = cx.subscribe_in(&input, window, |this: &mut FuzzyOverlay, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.refilter(cx);
                }
            });
            FuzzyOverlay {
                ranked: rank("", &labels.iter().map(|l| vec![l.as_str()]).collect::<Vec<_>>()),
                labels,
                selected,
                highlighted: 0,
                input: input.clone(),
                scroll: ScrollHandle::new(),
                bounds,
                up,
                available,
                on_pick: Rc::new(move |index, window, cx| {
                    // The parent always shows what was picked (`selectedItem`),
                    // unless its items were swapped while this list was open:
                    // the index is one of the old list, and the parent sets
                    // the selection when it has applied the pick.
                    let _ = this.update(cx, |d, cx| {
                        if Rc::ptr_eq(&d.items, &items) {
                            d.set_selected(Some(index), cx);
                        }
                    });
                    if let Some(item) = items.get(index) {
                        on_select(item, window, cx);
                    }
                }),
                _subscription: subscription,
            }
        });
        let options = ModalOptions { backdrop: Backdrop::Clear, ..Default::default() };
        open_modal_with(window, cx, AnyView::from(overlay), focus, options);
    }
}

impl<T: Clone + 'static> Render for FuzzyDropdown<T> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let current = self.current_label();
        let bounds = self.bounds.clone();
        let trigger = div()
            .id("fuzzy-dropdown")
            .relative()
            .w_full()
            .px(px(12.0))
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .rounded(px(8.0))
            .bg(p.background.hsla())
            .border_1()
            .border_color(p.input_border.hsla())
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.open(window, cx)))
            // Records where the box is so the overlay can sit against it.
            .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().size_full())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(13.0))
                    .when_some(current.clone(), |d, label| d.font_weight(FontWeight::SEMIBOLD).text_color(p.primary_text().hsla()).child(label))
                    .when(current.is_none(), |d| d.text_color(p.dim_text(0.4).hsla()).child(self.hint.clone())),
            )
            .child(svg().path(IconName::KeyboardArrowDown.path()).size(px(20.0)).flex_shrink_0().text_color(p.text.hsla()));
        key_stop("fuzzy-dropdown", trigger)
    }
}

struct FuzzyOverlay {
    labels: Vec<String>,
    selected: Option<usize>,
    ranked: Vec<Ranked>,
    highlighted: usize,
    input: Entity<InputState>,
    scroll: ScrollHandle,
    bounds: Bounds<Pixels>,
    up: bool,
    available: f32,
    on_pick: PickCallback,
    _subscription: Subscription,
}

impl FuzzyOverlay {
    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value();
        let entries: Vec<Vec<&str>> = self.labels.iter().map(|l| vec![l.as_str()]).collect();
        self.ranked = rank(&query, &entries);
        self.highlighted = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    /// Closes first so a failing callback cannot leave the menu open.
    fn pick(&self, index: usize, window: &mut Window, cx: &mut App) {
        close_modal(window, cx);
        (self.on_pick)(index, window, cx);
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            key @ ("up" | "down") => {
                let delta = if key == "down" { 1 } else { -1 };
                self.highlighted = step(self.highlighted, self.ranked.len(), delta);
                self.scroll.scroll_to_item(self.highlighted);
                cx.notify();
                cx.stop_propagation();
            }
            "enter" => {
                if let Some(r) = self.ranked.get(self.highlighted) {
                    self.pick(r.index, window, cx);
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }
}

impl Render for FuzzyOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let query = self.input.read(cx).value();
        let accent = p.accent;
        let rows = self.ranked.iter().enumerate().map(|(row, r)| {
            let label = self.labels[r.index].clone();
            let highlighted = row == self.highlighted;
            let selected = self.selected == Some(r.index);
            let index = r.index;
            let runs = byte_ranges(&label, &r.positions).into_iter().map(|range| {
                (
                    range,
                    HighlightStyle {
                        color: Some(accent.hsla()),
                        font_weight: Some(FontWeight::BOLD),
                        background_color: Some(accent.with_alpha(0.2).hsla()),
                        ..Default::default()
                    },
                )
            });
            div()
                .id(("fuzzy-row", row))
                .flex_shrink_0()
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .border_l(px(3.0))
                .border_color(if highlighted { p.primary } else { Rgba8 { r: 0, g: 0, b: 0, a: 0 } }.hsla())
                .when(highlighted, |d| d.bg(p.primary.with_alpha(0.18).hsla()))
                .when(!highlighted && selected, |d| d.bg(p.ink().with_alpha(0.05).hsla()))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.primary_text().hsla())
                        .child(StyledText::new(label).with_highlights(runs)),
                )
                .when(selected, |d| {
                    d.child(svg().path(IconName::Check.path()).size(px(16.0)).ml(px(8.0)).flex_shrink_0().text_color(p.primary.hsla()))
                })
        });

        let body = if self.ranked.is_empty() {
            div()
                .py(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .text_size(px(12.0))
                .text_color(p.dim_text(0.6).hsla())
                .child(format!("No items match \"{query}\""))
                .into_any_element()
        } else {
            div()
                .id("fuzzy-rows")
                .py(px(4.0))
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(rows)
                .into_any_element()
        };

        let clear = (!query.is_empty()).then(|| {
            let input = self.input.clone();
            div()
                .id("fuzzy-clear")
                .ml(px(8.0))
                .flex_shrink_0()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    input.update(cx, |s, cx| s.set_value("", window, cx));
                    this.refilter(cx);
                }))
                .child(svg().path(IconName::Close.path()).size(px(16.0)).text_color(p.dim_text(0.6).hsla()))
        });

        // Under the box (4 px gap) or above it, aligned to its left edge.
        let (anchor, position) = if self.up {
            (Anchor::BottomLeft, point(self.bounds.left(), self.bounds.top() - px(4.0)))
        } else {
            (Anchor::TopLeft, point(self.bounds.left(), self.bounds.bottom() + px(4.0)))
        };
        let _ = window;
        anchored().anchor(anchor).position(position).child(swallow_mouse_down(
            div()
                .id("fuzzy-overlay")
                .w(self.bounds.size.width)
                .max_h(px(self.available))
                .flex()
                .flex_col()
                .overflow_hidden()
                .rounded(px(10.0))
                .bg(p.surface.hsla())
                .border(px(1.5))
                .border_color(p.primary.with_alpha(0.6).hsla())
                .shadow(vec![BoxShadow {
                    color: Rgba8 { r: 0, g: 0, b: 0, a: 0x80 }.hsla(),
                    offset: point(px(0.0), px(8.0)),
                    blur_radius: px(16.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                // Before the input sees them: arrows move the highlight,
                // Enter picks.
                .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.on_key(e, window, cx)))
                .child(
                    div().p(px(10.0)).flex_shrink_0().child(
                        div()
                            .px(px(10.0))
                            .py(px(8.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .rounded(px(6.0))
                            .bg(p.background.hsla())
                            .border_1()
                            .border_color(p.input_outline().hsla())
                            .child(svg().path(IconName::Search.path()).size(px(18.0)).flex_shrink_0().text_color(p.primary.hsla()))
                            .child(
                                div()
                                    .flex_1()
                                    .ml(px(8.0))
                                    .text_size(px(13.0))
                                    .child(Input::new(&self.input).appearance(false).bordered(false).focus_bordered(false)),
                            )
                            .children(clear),
                    ),
                )
                .child(div().h(px(1.0)).w_full().flex_shrink_0().bg(p.input_border.hsla()))
                .child(body),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_down_when_there_is_room() {
        assert_eq!(placement(100.0, 130.0, 900.0), (false, 360.0));
    }

    #[test]
    fn opens_up_when_cramped_below_and_roomier_above() {
        let (up, h) = placement(500.0, 530.0, 600.0);
        assert!(up);
        assert_eq!(h, 360.0);
        // Less room above than below: stays down, height is what is left.
        assert_eq!(placement(100.0, 130.0, 300.0), (false, 154.0));
    }

    #[test]
    fn height_never_drops_below_100() {
        assert_eq!(placement(10.0, 30.0, 60.0), (false, 100.0));
    }

    use crate::shell::root::test_support::{modal_count, root_window};
    use gpui::TestAppContext;
    use std::cell::RefCell;

    // The overlay's capture handler must see up/down/enter before the
    // search input's own bindings do.
    #[gpui::test]
    fn arrows_and_enter_work_in_the_search_box(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let picked: Rc<RefCell<Vec<&'static str>>> = Rc::default();
        let log = picked.clone();
        let dropdown = cx.update(|_, cx| {
            cx.new(|_| {
                FuzzyDropdown::new(vec!["alpha", "beta", "gamma"], |s| s.to_string(), Some(0), move |s, _, _| {
                    log.borrow_mut().push(*s)
                })
            })
        });
        let open = |cx: &mut gpui::VisualTestContext| {
            dropdown.update_in(cx, |d, window, cx| d.open(window, cx));
            cx.run_until_parked();
        };

        open(cx);
        assert_eq!(modal_count(&root, cx), 1);
        cx.simulate_keystrokes("down down enter");
        assert_eq!(modal_count(&root, cx), 0);
        assert_eq!(*picked.borrow(), ["gamma"]);
        assert_eq!(dropdown.read_with(cx, |d, _| d.selected), Some(2));

        // Up from the first row wraps to the last.
        open(cx);
        cx.simulate_keystrokes("up enter");
        assert_eq!(picked.borrow().last(), Some(&"gamma"));

        // Typing filters; Enter picks the best match.
        open(cx);
        cx.simulate_input("bet");
        cx.simulate_keystrokes("enter");
        assert_eq!(picked.borrow().last(), Some(&"beta"));
        assert_eq!(dropdown.read_with(cx, |d, _| d.selected), Some(1));
    }

    // The Settings page swaps the font sizes when a write ends, which can
    // be while the list is open.
    #[gpui::test]
    fn a_pick_from_a_list_that_was_swapped_while_open(cx: &mut TestAppContext) {
        let (_root, cx) = root_window(cx);
        let picked: Rc<RefCell<Vec<u32>>> = Rc::default();
        let log = picked.clone();
        let dropdown = cx.update(|_, cx| {
            cx.new(|_| FuzzyDropdown::new(vec![16, 17, 18, 20], |n| format!("{n} pt"), Some(1), move |n, _, _| log.borrow_mut().push(*n)))
        });
        dropdown.update_in(cx, |d, window, cx| d.open(window, cx));
        cx.run_until_parked();
        // 17 goes out of use and out of the list; 18 is selected now.
        dropdown.update(cx, |d, cx| d.set_items(vec![16, 18, 20], Some(1), cx));
        let shown: (Vec<String>, Option<String>) = dropdown.read_with(cx, |d, _| (d.labels(), d.current_label()));
        assert_eq!(shown, (vec!["16 pt".to_string(), "18 pt".to_string(), "20 pt".to_string()], Some("18 pt".to_string())));
        // The open list still shows the four: its third row is 18.
        cx.simulate_keystrokes("down down enter");
        cx.run_until_parked();
        assert_eq!(*picked.borrow(), [18], "the item of the list that was open");
        // The box does not take the old index for the new list (20 pt).
        assert_eq!(dropdown.read_with(cx, |d, _| d.current_label()), Some("18 pt".to_string()));

        // A selection past the end shows the hint, without a panic.
        dropdown.update(cx, |d, cx| d.set_items(vec![1, 2], Some(7), cx));
        assert_eq!(dropdown.read_with(cx, |d, _| d.current_label()), None);
    }

    #[test]
    fn highlight_ranges_follow_chars_not_bytes() {
        assert_eq!(byte_ranges("aéb", &[1, 2]), vec![1..3, 3..4]);
        assert!(byte_ranges("ab", &[5]).is_empty());
    }
}
