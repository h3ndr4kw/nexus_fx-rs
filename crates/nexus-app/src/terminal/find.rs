//! Find in the terminal (`lib/widgets/terminal_find_bar.dart`): the floating
//! bar, its search and the moving between the matches.

use std::time::{Duration, Instant};

use gpui::{
    AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, div, px,
};
use gpui_component::input::{Escape, Input, InputEvent, InputState, SelectAll};
use nexus_core::terminal::engine::Scroll;
use nexus_core::terminal::search::{Found, Match, Pattern, SearchQuery};

use crate::assets::IconName;
use crate::runbook::sidebar::tool_button;
use crate::terminal::view::TerminalView;
use crate::theme::Theme;

const TYPING_PAUSE: Duration = Duration::from_millis(120);
/// New output searches again at most this often, and less often when a
/// search is slow: it holds up the terminal's thread.
const REFRESH: Duration = Duration::from_millis(500);
/// A longer selection does not fill the field.
const SEED_LIMIT: usize = 200;

pub(super) struct FindBar {
    pub input: Entity<InputState>,
    case_sensitive: bool,
    regex: bool,
    pub found: Found,
    pub current: Option<usize>,
    /// The text of the last change: the field says "changed" for keys it
    /// leaves alone too (Enter).
    text: String,
    /// The frame's output count the last search has seen.
    searched: u64,
    /// The search under way; an answer to an older one is dropped.
    generation: u64,
    cost: Duration,
    /// A search is on its way: output does not start another.
    searching: bool,
    /// Enter, waiting for a search of the buffer as it is now.
    step: Option<bool>,
    /// The field takes the keyboard again at the next draw.
    take_focus: bool,
    typing: Option<Task<()>>,
    refresh: Option<Task<()>>,
    _changes: Subscription,
}

/// The selection as a first query: one short line.
fn seed(selected: &str) -> Option<&str> {
    let text = selected.trim();
    (!text.is_empty() && !text.contains('\n') && text.chars().count() <= SEED_LIMIT).then_some(text)
}

impl TerminalView {
    /// Whether the keyboard is the terminal's or its find field's.
    pub fn has_keyboard(&self, window: &Window, cx: &gpui::App) -> bool {
        self.focus_handle().contains_focused(window, cx)
            || self.find.as_ref().is_some_and(|f| f.input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// `openFind`: a second call brings the keyboard back to the field.
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in buffer"));
            let changes = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.find_typed(cx),
                InputEvent::PressEnter { shift, .. } => this.find_enter(!shift, window, cx),
                _ => {}
            });
            self.find = Some(FindBar {
                input,
                case_sensitive: false,
                regex: false,
                found: Found::default(),
                current: None,
                text: String::new(),
                searched: 0,
                generation: 0,
                cost: Duration::ZERO,
                searching: false,
                step: None,
                take_focus: false,
                typing: None,
                refresh: None,
                _changes: changes,
            });
        }
        // A menu that closes gives the keyboard back to the terminal at the
        // next draw, after this: the field takes it again then.
        if let Some(find) = self.find.as_mut() {
            find.take_focus = true;
        }
        self.focus_find(window, cx);
        if self.has_selection() {
            let terminal = self.terminal.clone();
            cx.spawn_in(window, async move |this, cx| {
                let Some(selected) = terminal.selection_text().await else { return };
                let _ = this.update_in(cx, |this, window, cx| {
                    let (Some(text), Some(find)) = (seed(&selected), this.find.as_ref()) else { return };
                    let text = text.to_string();
                    find.input.update(cx, |input, cx| input.set_value(text, window, cx));
                    this.focus_find(window, cx);
                    this.search(false, cx);
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// The keyboard in the field, its text selected.
    fn focus_find(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        find.input.update(cx, |input, cx| input.focus(window, cx));
        window.defer(cx, |window, cx| window.dispatch_action(Box::new(SelectAll), cx));
    }

    /// At the draw: the keyboard the field still waits for.
    pub(super) fn settle_find_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.as_mut().is_some_and(|f| std::mem::take(&mut f.take_focus)) {
            self.focus_find(window, cx);
        }
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            self.terminal.highlight(None);
            window.focus(self.focus_handle(), cx);
            cx.notify();
        }
    }

    fn find_query(&self, cx: &gpui::App) -> Option<SearchQuery> {
        let find = self.find.as_ref()?;
        Some(SearchQuery { text: find.input.read(cx).value().to_string(), case_sensitive: find.case_sensitive, regex: find.regex })
    }

    fn find_typed(&mut self, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else { return };
        let text = find.input.read(cx).value().to_string();
        if find.text == text {
            return;
        }
        find.text = text;
        // What was waiting was about the old text.
        find.refresh = None;
        find.step = None;
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_PAUSE).await;
            let _ = this.update(cx, |this, cx| this.search(false, cx));
        });
        if let Some(find) = self.find.as_mut() {
            find.typing = Some(timer);
        }
    }

    /// `_runSearch`. `keep` holds the current match across a search caused by
    /// new output, and leaves the view alone; otherwise the match nearest the
    /// bottom is taken and shown.
    fn search(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(query) = self.find_query(cx) else { return };
        let output = self.terminal.frame().output;
        let Some(find) = self.find.as_mut() else { return };
        find.text = query.text.clone();
        find.typing = None;
        find.refresh = None;
        find.searching = true;
        find.searched = output;
        find.generation += 1;
        let generation = find.generation;
        // A query that does not compile highlights nothing.
        self.terminal.highlight(Pattern::new(&query).ok().flatten().map(|_| query.clone()));
        let terminal = self.terminal.clone();
        cx.spawn(async move |this, cx| {
            let started = Instant::now();
            let found = terminal.search(query).await;
            let cost = started.elapsed();
            let _ = this.update(cx, |this, cx| {
                let Some(find) = this.find.as_mut().filter(|f| f.generation == generation) else { return };
                let previous = find.current.filter(|_| keep).and_then(|i| find.found.matches.get(i)).copied();
                find.current = found.matches.len().checked_sub(1);
                if let Some(at) = previous
                    && let Some(i) = found.matches.iter().position(|m| (m.start_row, m.start_col) >= (at.start_row, at.start_col))
                {
                    find.current = Some(i);
                }
                find.found = found;
                find.cost = cost;
                find.searching = false;
                if let Some(up) = find.step.take() {
                    this.move_current(up);
                } else if previous.is_none() {
                    this.reveal_match();
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Output since the last search: another one, when the pause is over.
    pub(super) fn follow_output(&mut self, output: u64, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else { return };
        if find.searched == output || find.searching || find.refresh.is_some() || find.typing.is_some() || find.input.read(cx).value().is_empty() {
            return;
        }
        let pause = REFRESH.max(find.cost * 4);
        find.refresh = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            let _ = this.update(cx, |this, cx| this.search(true, cx));
        }));
    }

    /// Enter acts on what is typed: a search still waiting runs at once.
    fn find_enter(&mut self, up: bool, _: &mut Window, cx: &mut Context<Self>) {
        if self.find.as_ref().is_some_and(|f| f.typing.is_some()) {
            self.search(false, cx);
        } else {
            self.step_find(up, cx);
        }
    }

    /// To an older match (`up`) or a newer one, around the ends. Rows move
    /// as output comes in, so after new output the buffer is searched first.
    fn step_find(&mut self, up: bool, cx: &mut Context<Self>) {
        let output = self.terminal.frame().output;
        let Some(find) = self.find.as_mut() else { return };
        if find.searching || find.searched != output {
            find.step = Some(up);
            if !find.searching {
                self.search(true, cx);
            }
            return;
        }
        self.move_current(up);
        cx.notify();
    }

    fn move_current(&mut self, up: bool) {
        let Some(find) = self.find.as_mut() else { return };
        let n = find.found.matches.len();
        if n == 0 {
            return;
        }
        let at = find.current.unwrap_or(0);
        find.current = Some(if up { (at + n - 1) % n } else { (at + 1) % n });
        self.reveal_match();
    }

    /// A match out of view is brought to the middle.
    fn reveal_match(&mut self) {
        let Some(m) = self.current_match() else { return };
        let bar = self.terminal.frame().scrollbar;
        if m.start_row < bar.offset || m.start_row >= bar.offset + bar.viewport_rows {
            self.terminal.scroll(Scroll::ToRow(m.start_row.saturating_sub(bar.viewport_rows / 2)));
        }
    }

    pub(super) fn current_match(&self) -> Option<Match> {
        let find = self.find.as_ref()?;
        find.found.matches.get(find.current?).copied()
    }

    /// The bar's words for what was found.
    pub(super) fn find_status(&self, cx: &gpui::App) -> String {
        let Some(find) = &self.find else { return String::new() };
        let n = find.found.matches.len();
        if find.found.invalid {
            "Invalid regex".into()
        } else if find.input.read(cx).value().is_empty() {
            String::new()
        } else if n == 0 {
            "No results".into()
        } else {
            let more = if find.found.truncated { "+" } else { "" };
            format!("{} of {n}{more}", find.current.map_or(0, |i| i + 1))
        }
    }

    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let find = self.find.as_ref()?;
        let p = cx.global::<Theme>().palette();
        let any = !find.found.matches.is_empty();
        let failed = find.found.invalid || (!find.input.read(cx).value().is_empty() && !any);
        let this = cx.entity().downgrade();
        let step = |up: bool| {
            let this = this.clone();
            move |_: &mut Window, cx: &mut gpui::App| {
                let _ = this.update(cx, |view, cx| view.step_find(up, cx));
            }
        };
        let toggle = |id: &'static str, label: &'static str, tip: &'static str, on: bool, regex: bool| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if on { p.accent.hsla() } else { gpui::transparent_black() })
                .when_on(on, p.accent.with_alpha(0.25).hsla())
                .text_size(px(11.0))
                .text_color(if on { p.text } else { p.dim_text(0.6) }.hsla())
                .cursor_pointer()
                .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(tip).build(window, cx))
                .child(label)
                .on_click(cx.listener(move |view, _, window, cx| {
                    let Some(find) = view.find.as_mut() else { return };
                    if regex {
                        find.regex = !find.regex;
                    } else {
                        find.case_sensitive = !find.case_sensitive;
                    }
                    view.focus_find(window, cx);
                    view.search(false, cx);
                }))
        };
        let close = this.clone();
        Some(
            div()
                .id("terminal-find")
                .debug_selector(|| "terminal-find".to_string())
                .absolute()
                .top(px(8.0))
                .right(px(16.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(p.input_border.hsla())
                .bg(p.surface.hsla())
                .shadow_md()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                // The field takes Escape as an action of its own.
                .capture_action(cx.listener(|view, _: &Escape, window, cx| {
                    cx.stop_propagation();
                    view.close_find(window, cx);
                }))
                .on_key_down(cx.listener(|view, e: &KeyDownEvent, window, cx| {
                    let m = e.keystroke.modifiers;
                    match e.keystroke.key.as_str() {
                        "f3" => view.find_enter(!m.shift, window, cx),
                        "escape" => view.close_find(window, cx),
                        "f" if m.control || m.platform => view.open_find(window, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .child(div().w(px(220.0)).child(Input::new(&find.input)))
                .child(toggle("terminal-find-case", "Aa", "Match case", find.case_sensitive, false))
                .child(toggle("terminal-find-regex", ".*", "Use regular expression", find.regex, true))
                .child(
                    div()
                        .debug_selector(|| "terminal-find-status".to_string())
                        .min_w(px(72.0))
                        .text_size(px(11.0))
                        .text_color(if failed { p.error } else { p.dim_text(0.6) }.hsla())
                        .child(SharedString::from(self.find_status(cx))),
                )
                .child(tool_button("terminal-find-previous", IconName::ArrowUpward, 16.0, "Previous match (Enter)", any, false, p, step(true)))
                .child(tool_button("terminal-find-next", IconName::ArrowDownward, 16.0, "Next match (Shift+Enter)", any, false, p, step(false)))
                .child(tool_button("terminal-find-close", IconName::Close, 14.0, "Close (Esc)", true, false, p, move |window, cx| {
                    let _ = close.update(cx, |view, cx| view.close_find(window, cx));
                })),
        )
    }
}

/// The fill of a toggle that is on.
trait WhenOn {
    fn when_on(self, on: bool, fill: gpui::Hsla) -> Self;
}

impl<E: Styled> WhenOn for E {
    fn when_on(self, on: bool, fill: gpui::Hsla) -> Self {
        if on { self.bg(fill) } else { self }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
    use nexus_core::connection::ConnectionStatus;
    use nexus_core::paths::AppPaths;
    use nexus_core::settings::{AppTheme, TerminalThemeMode};
    use nexus_core::workspace::{Workspace, WorkspaceConfig};

    use super::*;
    use crate::shell::root::Root;
    use crate::theme::Theme;

    #[test]
    fn a_short_single_line_selection_is_the_first_query() {
        assert_eq!(seed("  eth0 \n"), Some("eth0"));
        assert_eq!(seed("a\nb"), None);
        assert_eq!(seed("   "), None);
        assert_eq!(seed(&"x".repeat(201)), None);
    }

    fn wait_until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
        for _ in 0..400 {
            cx.executor().advance_clock(Duration::from_millis(150));
            cx.run_until_parked();
            if f(cx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out waiting for {what}");
    }

    /// A local terminal that shows `needle` once and then twice on one line.
    fn open(cx: &mut TestAppContext) -> (Entity<Root>, Entity<TerminalView>, &mut VisualTestContext) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("nexus-find-test-{}-{n}", std::process::id()));
        let workspace = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(&home, &home.join("Documents")),
            prompter: Arc::new(nexus_core::known_hosts::RejectAll),
            runtime: None,
        });
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::FollowAppTheme });
        });
        // A real shell answers on its own threads.
        cx.executor().allow_parking();
        let (root, cx) = cx.add_window_view(|window, cx| Root::new(workspace, "Test".into(), window, cx));
        let nexus = root.read_with(cx, |r, _| r.nexus().clone());
        let id = nexus.update(cx, |v, cx| v.open_profile("sess_local_default", cx)).unwrap();
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        wait_until(cx, "the shell", |_| matches!(ws.status(id), Some(ConnectionStatus::Connected { .. })));
        let view = nexus.read_with(cx, |v, _| v.active_terminal().cloned()).unwrap();
        let focus = view.read_with(cx, |v, _| v.focus_handle().clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        ws.terminal(id).unwrap().feed_local(b"\r\nzzqneedle\r\nzzqneedle zzqneedle\r\n".to_vec());
        (root, view, cx)
    }

    fn keys(cx: &mut VisualTestContext, keys: &str) {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    }

    fn status(view: &Entity<TerminalView>, cx: &mut VisualTestContext) -> String {
        view.read_with(cx, |v, cx| v.find_status(cx))
    }

    #[gpui::test]
    fn ctrl_f_finds_enter_walks_up_and_esc_closes(cx: &mut TestAppContext) {
        let (_root, view, cx) = open(cx);
        keys(cx, "ctrl-f");
        assert!(cx.debug_bounds("terminal-find").is_some());
        keys(cx, "z z q n e e d l e");
        wait_until(cx, "the matches", |cx| status(&view, cx) == "3 of 3");
        keys(cx, "enter");
        wait_until(cx, "2 of 3", |cx| status(&view, cx) == "2 of 3");
        keys(cx, "shift-enter");
        wait_until(cx, "3 of 3", |cx| status(&view, cx) == "3 of 3");
        keys(cx, "shift-enter");
        wait_until(cx, "1 of 3", |cx| status(&view, cx) == "1 of 3");
        keys(cx, "f3");
        wait_until(cx, "3 of 3", |cx| status(&view, cx) == "3 of 3");
        keys(cx, "escape");
        assert!(cx.debug_bounds("terminal-find").is_none());
        assert!(cx.update(|window, cx| view.read(cx).focus_handle().is_focused(window)));
    }

    #[gpui::test]
    fn the_toggles_search_again_and_a_bad_regex_is_told(cx: &mut TestAppContext) {
        let (_root, view, cx) = open(cx);
        keys(cx, "ctrl-f");
        keys(cx, "Z Z Q");
        wait_until(cx, "the matches", |cx| status(&view, cx) == "3 of 3");
        let at = cx.debug_bounds("terminal-find-case").unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        wait_until(cx, "match case", |cx| status(&view, cx) == "No results");
        let at = cx.debug_bounds("terminal-find-regex").unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        keys(cx, "(");
        wait_until(cx, "the error", |cx| status(&view, cx) == "Invalid regex");
    }

    #[gpui::test]
    fn find_from_the_menu_types_in_the_field_not_in_the_shell(cx: &mut TestAppContext) {
        let (_root, view, cx) = open(cx);
        let at = cx.debug_bounds("nexus-page").unwrap().center();
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        cx.run_until_parked();
        let item = cx.debug_bounds("popup-menu-row-4").expect("the menu entry").center();
        cx.simulate_click(item, Modifiers::default());
        cx.run_until_parked();
        keys(cx, "z z q");
        assert_eq!(view.read_with(cx, |v, cx| v.find.as_ref().unwrap().input.read(cx).value().to_string()), "zzq");
    }
}
