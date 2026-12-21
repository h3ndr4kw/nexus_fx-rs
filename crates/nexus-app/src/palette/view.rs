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
use crate::palette::selection::Selection;
use crate::sessions::dialog::open_many_prompt;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::app_dialog::{ConfirmSpec, app_confirm};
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

/// Called with what was chosen: one entry, or several sessions in list order.
type PaletteSelectCallback = Rc<dyn Fn(Vec<PaletteEntry>, &mut Window, &mut App)>;

pub struct CommandPalette {
    entries: Vec<PaletteEntry>,
    shown: Vec<usize>,
    selection: Selection,
    input: Entity<InputState>,
    scroll: ScrollHandle,
    on_select: PaletteSelectCallback,
    _subscription: Subscription,
}

impl CommandPalette {
    /// Opens the palette over `entries`. Choosing a row, or picking several
    /// sessions and pressing Enter, closes it and calls `on_select`; Escape
    /// or a click outside closes it without.
    pub fn open(
        window: &mut Window,
        cx: &mut App,
        entries: Vec<PaletteEntry>,
        on_select: impl Fn(Vec<PaletteEntry>, &mut Window, &mut App) + 'static,
    ) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Type a command or search sessions..."));
        let focus = input.read(cx).focus_handle(cx);
        let palette = cx.new(|cx| {
            let subscription = cx.subscribe_in(&input, window, |this: &mut CommandPalette, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value();
                    this.shown = filter(&this.entries, &query);
                    this.selection.reset();
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
            });
            CommandPalette {
                shown: filter(&entries, ""),
                entries,
                selection: Selection::default(),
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

    fn choose(&self, entries: Vec<PaletteEntry>, window: &mut Window, cx: &mut App) {
        close_modal(window, cx);
        (self.on_select)(entries, window, cx);
    }

    /// Which shown rows are sessions: only those can be picked.
    fn pickable(&self) -> Vec<bool> {
        self.shown.iter().map(|&i| matches!(self.entries[i], PaletteEntry::Session { .. })).collect()
    }

    /// Enter: the picks when there are any, else the cursor row.
    fn choose_selected(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.selection.picks() {
            Some(rows) => {
                let picked = rows.into_iter().map(|row| self.entries[self.shown[row]].clone()).collect();
                self.open_sessions(picked, window, cx);
            }
            None => {
                if let Some(&i) = self.shown.get(self.selection.cursor()) {
                    self.choose(vec![self.entries[i].clone()], window, cx);
                }
            }
        }
    }

    /// Ctrl+Enter: every session the palette shows.
    fn choose_all_shown(&self, window: &mut Window, cx: &mut Context<Self>) {
        let sessions = self
            .shown
            .iter()
            .map(|&i| &self.entries[i])
            .filter(|e| matches!(e, PaletteEntry::Session { .. }))
            .cloned()
            .collect();
        self.open_sessions(sessions, window, cx);
    }

    /// Several sessions at once: more than ten ask first, as in the
    /// Sessions dialog; cancelling keeps the palette.
    fn open_sessions(&self, sessions: Vec<PaletteEntry>, window: &mut Window, cx: &mut Context<Self>) {
        if sessions.is_empty() {
            return;
        }
        let Some((title, message)) = open_many_prompt(sessions.len()) else {
            return self.choose(sessions, window, cx);
        };
        let this = cx.entity().downgrade();
        let spec = ConfirmSpec::new(title, message).confirm_label("Open").icon(IconName::PlayArrow);
        app_confirm(window, cx, spec, move |open, window, cx| {
            if open {
                let _ = this.update(cx, |p, cx| p.choose(sessions.clone(), window, cx));
            }
        });
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        let ctrl = m.control || m.platform;
        let only_ctrl = ctrl && !m.shift && !m.alt;
        let only_shift = m.shift && !ctrl && !m.alt;
        match e.keystroke.key.as_str() {
            "up" | "down" => {
                let delta = if e.keystroke.key == "down" { 1 } else { -1 };
                if only_ctrl {
                    self.selection.move_keeping(delta, &self.pickable());
                } else if only_shift {
                    self.selection.extend_by(delta, &self.pickable());
                } else {
                    self.selection.move_by(delta, self.shown.len());
                }
                self.scroll.scroll_to_item(self.selection.cursor());
                cx.notify();
                cx.stop_propagation();
            }
            // Ctrl+Space picks or drops the cursor session: the text never
            // sees it, and quick connect does not open again.
            "space" if only_ctrl => {
                if !e.is_held {
                    self.selection.toggle(self.selection.cursor(), &self.pickable());
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "enter" => {
                // Dart's Ctrl+Enter opens the session's web UI
                // (`_onCtrlEnter`), which is not ported; here it opens every
                // session found, as in the Sessions dialog.
                if !e.is_held {
                    if only_ctrl {
                        self.choose_all_shown(window, cx);
                    } else if !ctrl {
                        self.choose_selected(window, cx);
                    }
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn render_row(&self, row: usize, entry: &PaletteEntry, p: &AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.selection.highlights(row);
        let cursor_only = self.selection.is_cursor_only(row);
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
            // The keyboard cursor outside the picks (Ctrl+Arrow).
            .when(cursor_only, |d| d.border_1().border_color(accent.hsla()))
            // Ctrl+click picks or drops a session; a click opens the row.
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                let m = e.modifiers();
                if m.control || m.platform {
                    this.selection.toggle(row, &this.pickable());
                    cx.notify();
                } else {
                    this.choose(vec![entry_for_click.clone()], window, cx);
                }
            }))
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
                .child(body)
                // How many sessions Enter opens.
                .when(self.selection.count() > 1, |d| {
                    d.child(div().h(px(1.0)).w_full().bg(p.input_border.hsla())).child(
                        div()
                            .debug_selector(|| "palette-selected-count".to_string())
                            .px(px(16.0))
                            .py(px(8.0))
                            .text_size(px(12.0))
                            .text_color(p.muted().hsla())
                            .child(format!("{} selected", self.selection.count())),
                    )
                }),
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

#[cfg(test)]
mod view_tests {
    use std::cell::RefCell;

    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::shell::root::Root;
    use crate::shell::root::test_support::{modal_count, root_window};

    type Chosen = Rc<RefCell<Vec<String>>>;

    fn session(name: &str) -> PaletteEntry {
        PaletteEntry::Session { id: format!("id_{name}"), label: name.into(), subtitle: String::new(), local: false }
    }

    /// The palette over `names`, recording what it hands out.
    fn open_palette<'a>(
        names: &[&str],
        extra: Vec<PaletteEntry>,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Root>, &'a mut VisualTestContext, Chosen) {
        let (root, cx) = root_window(cx);
        let mut entries: Vec<PaletteEntry> = names.iter().map(|n| session(n)).collect();
        entries.extend(extra);
        let chosen: Chosen = Rc::default();
        let log = chosen.clone();
        cx.update(|window, cx| {
            CommandPalette::open(window, cx, entries, move |picked, _, _| {
                log.borrow_mut().extend(picked.into_iter().map(|e| match e {
                    PaletteEntry::Session { id, .. } => id,
                    other => other.label(),
                }));
            })
        });
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        (root, cx, chosen)
    }

    fn query(root: &Entity<Root>, cx: &mut VisualTestContext) -> String {
        let palette = crate::shell::root::test_support::top_modal::<CommandPalette>(root, cx).expect("the palette is on top");
        palette.read_with(cx, |p, cx| p.input.read(cx).value().to_string())
    }

    #[gpui::test]
    fn the_search_box_picks_sessions_and_enter_opens_them(cx: &mut TestAppContext) {
        let (root, cx, chosen) = open_palette(&["kng-01", "web", "kng-02", "kng-03"], vec![], cx);
        cx.simulate_input("kng");
        cx.run_until_parked();
        assert!(cx.debug_bounds("palette-selected-count").is_none(), "one session: no count");
        cx.simulate_keystrokes("shift-down ctrl-down ctrl-space");
        cx.run_until_parked();
        assert_eq!(query(&root, cx), "kng", "the keys did not edit the text");
        assert_eq!(modal_count(&root, cx), 1, "Ctrl+Space did not open quick connect again");
        assert!(cx.debug_bounds("palette-selected-count").is_some(), "the footer counts the picks");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(*chosen.borrow(), ["id_kng-01", "id_kng-02", "id_kng-03"]);
        assert_eq!(modal_count(&root, cx), 0);
    }

    #[gpui::test]
    fn dropping_every_pick_opens_nothing_and_a_new_query_starts_again(cx: &mut TestAppContext) {
        let (root, cx, chosen) = open_palette(&["a1", "a2", "a3"], vec![], cx);
        cx.simulate_keystrokes("ctrl-space");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(chosen.borrow().is_empty(), "nothing picked, nothing opens");
        assert_eq!(modal_count(&root, cx), 1);
        cx.simulate_input("a");
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert_eq!(*chosen.borrow(), ["id_a2"], "typing dropped the picks");
    }

    #[gpui::test]
    fn ctrl_enter_opens_every_session_found_and_not_the_commands(cx: &mut TestAppContext) {
        let (_root, cx, chosen) = open_palette(&["s1", "s2"], vec![PaletteEntry::ToggleSplitView], cx);
        cx.simulate_keystrokes("ctrl-enter");
        cx.run_until_parked();
        assert_eq!(*chosen.borrow(), ["id_s1", "id_s2"]);
    }

    #[gpui::test]
    fn more_than_ten_sessions_ask_first(cx: &mut TestAppContext) {
        let names: Vec<String> = (1..=11).map(|i| format!("n{i:02}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let (root, cx, chosen) = open_palette(&names, vec![], cx);
        cx.simulate_keystrokes("ctrl-enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2, "the question over the palette");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1, "cancelling keeps the palette");
        assert!(chosen.borrow().is_empty());
        cx.simulate_keystrokes("ctrl-enter");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(chosen.borrow().len(), 11);
        assert_eq!(modal_count(&root, cx), 0);
    }
}
