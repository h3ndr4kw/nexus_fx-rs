//! The Command Pane (`nexus_screen_command_pane.dart`): one box whose command
//! goes to several sessions, the picker of those, and the history.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, AppContext, Bounds, ClickEvent, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Point, Pixels, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{Enter, Input, InputEvent, InputState, MoveDown, MoveUp, Textarea, TextareaState};
use nexus_core::broadcast::{BroadcastTarget, TabSets, destructive_lines};

use crate::groups::model::group_tabs;
use nexus_core::connection::ConnectionStatus;
use nexus_core::runbook::run::{self, RunOptions};
use nexus_core::workspace::SessionId;

use crate::assets::IconName;
use crate::nexus::snippet_dialogs::SnippetPicker;
use crate::nexus::tabs::{Pane, Tab};
use crate::nexus::view::{NexusEvent, NexusView};
use crate::shell::title_bar::dart_tooltip;
use crate::shell::toast::ToastKind;
use crate::theme::palette::AppPalette;
use crate::widgets::app_dialog::{ConfirmSpec, app_confirm};
use crate::widgets::menu::{MenuItem, show_popup_menu};

const MONO: &str = crate::theme::MONO;
/// The room the terminals leave for the pane under them.
pub(crate) const PANE_ROOM: f32 = 68.0;
const HISTORY_SHOWN: usize = 15;

/// What the pane holds once it has been opened.
pub struct CommandPane {
    visible: bool,
    input: Entity<TextareaState>,
    search: Entity<InputState>,
    picker_open: bool,
    /// Where the node button was painted: a press there is not "outside" the
    /// picker, or the press would close it and the click open it again.
    nodes_button: Rc<Cell<Bounds<Pixels>>>,
    _changes: [Subscription; 2],
}

/// The command going out. Dropping it stops it.
pub struct Sending {
    task: tokio::task::JoinHandle<()>,
    _follow: gpui::Task<()>,
}

impl Drop for Sending {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn ids(tabs: &[Tab]) -> Vec<SessionId> {
    tabs.iter().map(|t| t.session).collect()
}

/// The first line of a history entry and, for several, how many.
fn history_label(command: &str) -> String {
    let lines: Vec<&str> = command.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    let first = lines.first().copied().unwrap_or(command);
    let first: String = first.chars().take(48).collect();
    if lines.len() > 1 { format!("{first}  ({} lines)", lines.len()) } else { first }
}

impl NexusView {
    pub fn command_pane_visible(&self) -> bool {
        self.command_pane.as_ref().is_some_and(|p| p.visible)
    }

    pub fn toggle_command_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_pane_visible() {
            self.hide_command_pane(cx);
            self.focus_active(window, cx);
        } else {
            self.show_command_pane(window, cx);
        }
    }

    pub(crate) fn show_command_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_pane.is_none() {
            let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 4).placeholder("Enter command to broadcast..."));
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search node by name or host..."));
            let typed = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            let searched = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            self.command_pane = Some(CommandPane { visible: false, input, search, picker_open: false, nodes_button: Default::default(), _changes: [typed, searched] });
        }
        if let Some(pane) = &mut self.command_pane {
            pane.visible = true;
            let input = pane.input.clone();
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    pub(crate) fn hide_command_pane(&mut self, cx: &mut Context<Self>) {
        if let Some(pane) = &mut self.command_pane {
            pane.visible = false;
            pane.picker_open = false;
            cx.notify();
        }
    }

    /// After tabs went away: the choice drops them, and without any tab there
    /// is nothing to send to.
    pub(crate) fn command_tabs_closed(&mut self, cx: &mut Context<Self>) {
        let (left, right, grouped) = self.tab_sets();
        self.selection.prune(&TabSets { left: &left, right: &right, grouped: &grouped });
        if left.is_empty() && right.is_empty() {
            // A group target stays (it never becomes `All` by itself).
            if self.selection.target() != BroadcastTarget::Groups {
                self.selection.select_all();
            }
            self.hide_command_pane(cx);
        }
    }

    /// Both strips and the tabs of the ticked groups (live: groups that are
    /// gone add nothing), as `Selection` reads them.
    pub(crate) fn tab_sets(&self) -> (Vec<SessionId>, Vec<SessionId>, Vec<SessionId>) {
        let (left, right) = (ids(self.tabs().left()), ids(self.tabs().right()));
        let grouped = if self.selection.target() == BroadcastTarget::Groups {
            let groups = self.workspace().groups();
            let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
            group_tabs(self.selection.groups(), &groups.groups(), &self.strip_tabs())
        } else {
            Vec::new()
        };
        (left, right, grouped)
    }

    /// What the nodes button says for a group target: `group <name>` or
    /// `<n> groups`; `None` for any other target (it shows the count).
    pub(crate) fn nodes_label(&self) -> Option<String> {
        if self.selection.target() != BroadcastTarget::Groups {
            return None;
        }
        let ticked = self.selection.groups();
        if ticked.len() != 1 {
            return Some(format!("{} groups", ticked.len()));
        }
        let id = ticked.iter().next()?;
        let groups = self.workspace().groups();
        let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
        let name = groups.get(id).map_or_else(|| id.clone(), |g| g.name.clone());
        Some(format!("group {name}"))
    }

    /// The `Groups` part of the node picker: a row per group (by name) with
    /// its open tabs; a click ticks or unticks it and the picker stays open.
    fn group_rows(&self, p: &AppPalette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let groups = self.workspace().groups();
        let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
        if !groups.is_on() {
            return Vec::new();
        }
        let strip = self.strip_tabs();
        let all = groups.groups();
        let ticking = self.selection.target() == BroadcastTarget::Groups;
        all.iter()
            .enumerate()
            .map(|(i, g)| {
                let only: std::collections::BTreeSet<String> = [g.id.clone()].into();
                let count = group_tabs(&only, &all, &strip).len();
                let on = ticking && self.selection.groups().contains(&g.id);
                let id = g.id.clone();
                div()
                    .id(("command-group", i))
                    .debug_selector(move || format!("command-group-{i}"))
                    .px(px(8.0))
                    .py(px(4.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .rounded(px(4.0))
                    .hover(|s| s.bg(p.primary.with_alpha(0.1).hsla()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.selection.toggle_group(&id);
                        cx.notify();
                    }))
                    .child(svg().path(IconName::FolderSpecialOutlined.path()).size(px(14.0)).flex_shrink_0().text_color(p.dim_text(0.8).hsla()))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.0)).child(SharedString::from(g.name.clone())))
                    .child(div().text_size(px(10.5)).text_color(p.dim_text(0.6).hsla()).child(count.to_string()))
                    .when(on, |d| d.child(svg().path(IconName::CheckCircle.path()).size(px(14.0)).flex_shrink_0().text_color(p.primary.hsla())))
                    .into_any_element()
            })
            .collect()
    }

    fn is_connected(&self, id: SessionId) -> bool {
        matches!(self.workspace().status(id), Some(ConnectionStatus::Connected { .. }))
    }

    /// The connected sessions a command would go to now.
    pub(crate) fn command_targets(&self) -> Vec<SessionId> {
        let (left, right, grouped) = self.tab_sets();
        let mut targets = self.selection.targets(&TabSets { left: &left, right: &right, grouped: &grouped }, self.tabs().is_split());
        targets.retain(|&id| self.is_connected(id));
        targets
    }

    /// What a `Synced with Command Pane` cell runs on, pane shown or not:
    /// the connected targets, else those still connecting (the run waits).
    pub(crate) fn synced_sessions(&self) -> Vec<SessionId> {
        let mut targets = self.command_targets();
        if targets.is_empty() {
            let (left, right, grouped) = self.tab_sets();
            targets = self.selection.targets(&TabSets { left: &left, right: &right, grouped: &grouped }, self.tabs().is_split());
            targets.retain(|&id| matches!(self.workspace().status(id), Some(ConnectionStatus::Connecting)));
        }
        targets
    }

    /// Why a `Synced` run has nowhere to go.
    pub(crate) fn no_synced_target_text(&self) -> String {
        let target = match self.selection.target() {
            BroadcastTarget::All => "all",
            BroadcastTarget::Left => "left",
            BroadcastTarget::Right => "right",
            BroadcastTarget::Custom => "custom",
            BroadcastTarget::Groups => "groups",
        };
        let tabs = self.tabs().left().len() + self.tabs().right().len();
        format!(
            "Broadcast has no target nodes (target: {target}, {} selected, {tabs} tabs). Pick nodes in the Command Pane.",
            self.command_picked().len()
        )
    }

    /// Every tab picked, connected or not: the marks of the picker.
    fn command_picked(&self) -> Vec<SessionId> {
        let (left, right, grouped) = self.tab_sets();
        self.selection.selected(&TabSets { left: &left, right: &right, grouped: &grouped })
    }

    pub(crate) fn command_text(&self, cx: &gpui::App) -> String {
        self.command_pane.as_ref().map(|p| p.input.read(cx).value().to_string()).unwrap_or_default()
    }

    fn set_command_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = &self.command_pane else { return };
        let end = text.len();
        pane.input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// Enter and the Run button (`_sendBroadcastCommand`).
    pub(crate) fn send_command_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending.is_some() {
            return;
        }
        let targets = self.command_targets();
        if targets.is_empty() {
            let place = match self.selection.target() {
                BroadcastTarget::Left => "left pane",
                BroadcastTarget::Right => "right pane",
                BroadcastTarget::Custom => "selected targets",
                BroadcastTarget::Groups => "the selected groups",
                BroadcastTarget::All => "active",
            };
            let text = format!("No connected SSH sessions in {place} to send command.");
            cx.emit(NexusEvent::Toast(text.into(), ToastKind::Error, Duration::from_secs(2)));
            return;
        }
        let text = self.command_text(cx);
        if text.trim().is_empty() {
            return;
        }
        let dangerous = destructive_lines(&text);
        if dangerous.is_empty() {
            return self.dispatch_command(text, targets, window, cx);
        }
        let n = targets.len();
        let spec = ConfirmSpec::new(
            "Run potentially destructive command?",
            format!(
                "The following line(s) match destructive patterns and will be executed on {n} node{}:",
                if n == 1 { "" } else { "s" }
            ),
        )
        .detail(dangerous.join("\n"))
        .confirm_label("Proceed & Execute")
        .icon(IconName::WarningAmberRounded)
        .danger();
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, spec, move |run, window, cx| {
                if run {
                    let (text, targets) = (text.clone(), targets.clone());
                    let _ = this.update(cx, |v, cx| v.dispatch_command(text, targets, window, cx));
                }
            });
        });
    }

    fn dispatch_command(&mut self, text: String, targets: Vec<SessionId>, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending.is_some() {
            return;
        }
        self.history.record(&text);
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let targets = targets.into_iter().map(|id| self.run_target(id)).collect();
        let task = self.workspace().runtime().spawn(run::broadcast(targets, lines, RunOptions::default()));
        let abort = task.abort_handle();
        let follow = cx.spawn_in(window, async move |this, cx| {
            // The runtime's task is watched from here, without blocking the window.
            while !abort.is_finished() {
                cx.background_executor().timer(Duration::from_millis(50)).await;
            }
            let _ = this.update_in(cx, |view, window, cx| {
                view.sending = None;
                // What was typed meanwhile stays.
                if view.command_text(cx) == text
                    && let Some(pane) = &view.command_pane
                {
                    pane.input.update(cx, |s, cx| s.set_value("", window, cx));
                }
                cx.notify();
            });
        });
        self.sending = Some(Sending { task, _follow: follow });
        cx.notify();
    }

    /// Up and Down walk the history from the first and the last line only.
    fn command_history_key(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pane) = &self.command_pane else { return false };
        let (value, cursor) = {
            let input = pane.input.read(cx);
            (input.value().to_string(), input.cursor())
        };
        let at = cursor.min(value.len());
        let edge = if up { !value[..at].contains('\n') } else { !value[at..].contains('\n') };
        if !edge {
            return false;
        }
        let found = if up { self.history.up(&value) } else { self.history.down() };
        match found {
            Some(text) => {
                self.set_command_text(text, window, cx);
                true
            }
            None => false,
        }
    }

    fn show_command_history(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let action = |label: String, enabled: bool, pick: Option<String>| {
            let this = this.clone();
            MenuItem::Action {
                label: label.into(),
                icon: None,
                shortcut: None,
                enabled,
                danger: false,
                on_click: Rc::new(move |window, cx| {
                    if let Some(text) = pick.clone() {
                        let _ = this.update(cx, |v, cx| v.set_command_text(text, window, cx));
                    }
                }),
            }
        };
        let mut items: Vec<MenuItem> =
            self.history.entries().iter().rev().take(HISTORY_SHOWN).map(|c| action(history_label(c), true, Some(c.clone()))).collect();
        if items.is_empty() {
            items.push(action("No history yet".into(), false, None));
        }
        show_popup_menu(window, cx, position, items);
    }

    /// Ctrl+K and its button: the chosen snippet fills the box, unsent.
    fn open_snippets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.workspace().paths().snippets_file();
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            SnippetPicker::open(window, cx, path, move |script, window, cx| {
                // After the dialog has handed the focus back.
                let this = this.clone();
                window.defer(cx, move |window, cx| {
                    let _ = this.update(cx, |v, cx| v.set_command_text(script, window, cx));
                });
            });
        });
    }

    fn set_picker(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = &mut self.command_pane else { return };
        pane.picker_open = open;
        let (input, search) = (pane.input.clone(), pane.search.clone());
        if open {
            // Groups changed on another PC show (and count) now (design §4.3).
            self.workspace().groups().lock().unwrap_or_else(|e| e.into_inner()).reload();
            search.update(cx, |s, cx| {
                s.set_value("", window, cx);
                s.focus(window, cx);
            });
        } else {
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    pub(crate) fn node_picker(&self, p: &AppPalette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pane = self.command_pane.as_ref().filter(|p| p.picker_open)?;
        let query = pane.search.read(cx).value().to_lowercase();
        let picked = self.command_picked();
        let total = self.tabs().left().len() + self.tabs().right().len();
        let group_rows = self.group_rows(p, cx);
        let rows: Vec<AnyElement> = [Pane::Left, Pane::Right]
            .into_iter()
            .flat_map(|side| self.tabs().tabs(side))
            .enumerate()
            .filter_map(|(i, tab)| {
                let session = tab.session;
                let host = match self.workspace().session_target(session) {
                    Some(t) if !t.is_local => t.host,
                    _ => "Local Shell".to_string(),
                };
                let shown = tab.title.to_lowercase().contains(&query) || host.to_lowercase().contains(&query);
                if !shown {
                    return None;
                }
                let online = if self.is_connected(session) { "online" } else { "offline" };
                let on = picked.contains(&session);
                Some(
                    div()
                        .id(("command-node", i))
                        .debug_selector(move || format!("command-node-{i}"))
                        .px(px(8.0))
                        .py(px(4.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_pointer()
                        .rounded(px(4.0))
                        .hover(|s| s.bg(p.primary.with_alpha(0.1).hsla()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let (left, right, grouped) = this.tab_sets();
                            this.selection.toggle(session, &TabSets { left: &left, right: &right, grouped: &grouped });
                            this.set_picker(false, window, cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().text_size(px(12.0)).child(SharedString::from(tab.title.clone())))
                                .child(div().truncate().text_size(px(10.5)).text_color(p.dim_text(0.6).hsla()).child(format!("{host} \u{2022} {online}"))),
                        )
                        .when(on, |d| d.child(svg().path(IconName::CheckCircle.path()).size(px(14.0)).flex_shrink_0().text_color(p.primary.hsla())))
                        .into_any_element(),
                )
            })
            .collect();
        let head = |id: &'static str, label: String| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(8.0))
                .py(px(3.0))
                .cursor_pointer()
                .rounded(px(4.0))
                .text_size(px(12.0))
                .text_color(p.primary.hsla())
                .hover(|s| s.bg(p.primary.with_alpha(0.1).hsla()))
                .child(label)
        };
        Some(
            div()
                .id("command-node-picker")
                .absolute()
                .left(px(8.0))
                .bottom(px(PANE_ROOM - 6.0))
                .w(px(280.0))
                .p(px(6.0))
                .flex()
                .flex_col()
                .bg(p.surface.hsla())
                .border_1()
                .border_color(p.input_border.hsla())
                .rounded(px(8.0))
                .shadow_lg()
                .occlude()
                .on_mouse_down_out(cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    if !this.command_pane.as_ref().is_some_and(|p| p.nodes_button.get().contains(&e.position)) {
                        this.set_picker(false, window, cx);
                    }
                }))
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.set_picker(false, window, cx);
                    }
                }))
                .child(Input::new(&pane.search))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .child(head("command-all", format!("All nodes ({total})")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.selection.select_all();
                            this.set_picker(false, window, cx);
                        })))
                        .child(head("command-none", "None".into()).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.selection.clear();
                            this.set_picker(false, window, cx);
                        }))),
                )
                .when(!group_rows.is_empty(), |d| {
                    d.child(div().px(px(8.0)).pt(px(4.0)).text_size(px(10.5)).text_color(p.dim_text(0.6).hsla()).child("Groups"))
                        .child(div().id("command-group-list").max_h(px(140.0)).overflow_y_scroll().flex().flex_col().children(group_rows))
                        .child(div().px(px(8.0)).pt(px(4.0)).text_size(px(10.5)).text_color(p.dim_text(0.6).hsla()).child("Nodes"))
                })
                .child(div().id("command-node-list").max_h(px(260.0)).overflow_y_scroll().flex().flex_col().children(rows))
                .into_any_element(),
        )
    }

    /// The pane floating over the bottom of the terminals.
    pub(crate) fn command_pane_overlay(&self, p: &AppPalette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pane = self.command_pane.as_ref().filter(|p| p.visible)?;
        let picked = self.command_picked().len();
        let targets = self.command_targets().len();
        let sending = self.sending.is_some();
        let can_run = !sending && targets > 0 && !self.command_text(cx).trim().is_empty();
        let hint = if sending {
            "Executing...".to_string()
        } else if targets == 0 {
            "No target node selected".to_string()
        } else if !can_run {
            "Enter command".to_string()
        } else {
            format!("Run on {targets} node{} (Enter)", if targets == 1 { "" } else { "s" })
        };
        let tool = |id: &'static str, icon: IconName, tip: String| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .flex_shrink_0()
                .h(px(28.0))
                .px(px(7.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .cursor_pointer()
                .rounded(px(6.0))
                .border_1()
                .border_color(p.input_border.hsla())
                .tooltip(dart_tooltip(tip))
                .child(svg().path(icon.path()).size(px(14.0)).text_color(p.dim_text(0.8).hsla()))
        };
        let nodes = tool("command-nodes", IconName::DnsOutlined, format!("Select target nodes ({picked} active)"))
            .when_some(self.nodes_label(), |d, label| {
                d.child(div().text_size(px(11.0)).text_color(p.primary.hsla()).whitespace_nowrap().child(label))
            })
            .when(picked > 0 && self.selection.target() != BroadcastTarget::Groups, |d| {
                d.child(div().font_family(MONO).text_size(px(11.0)).text_color(p.primary.hsla()).child(picked.to_string()))
            })
            .relative()
            .child({
                let painted = pane.nodes_button.clone();
                canvas(move |bounds, _, _| painted.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
            })
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                let open = this.command_pane.as_ref().is_some_and(|p| p.picker_open);
                this.set_picker(!open, window, cx);
            }));
        let snippets = tool("command-snippets", IconName::Terminal, "Snippets (Ctrl+K)".into())
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_snippets(window, cx)));
        let history = tool("command-history", IconName::Schedule, "Command History".into())
            .on_click(cx.listener(|this, e: &ClickEvent, window, cx| this.show_command_history(e.position(), window, cx)));
        let run = div()
            .id("command-run")
            .debug_selector(|| "command-run".to_string())
            .flex_shrink_0()
            .size(px(32.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .bg(if can_run || sending { p.primary } else { p.text.with_alpha(0.08) }.hsla())
            .tooltip(dart_tooltip(hint))
            .child(
                svg()
                    .path(if sending { IconName::Sync } else { IconName::PlayArrow }.path())
                    .size(px(18.0))
                    .text_color(if can_run || sending { p.background } else { p.dim_text(0.3) }.hsla()),
            )
            .when(can_run, |d| d.cursor_pointer().on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.send_command_pane(window, cx))));
        let bar = div()
            .id("command-pane")
            .debug_selector(|| "command-pane".to_string())
            .occlude()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(18.0))
            .border_1()
            .border_color(if sending { p.primary } else { p.text.with_alpha(0.22) }.hsla())
            .bg(p.surface.hsla())
            .shadow_lg()
            // A click here does not move the focused pane or reach a terminal.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let m = e.keystroke.modifiers;
                if e.keystroke.key == "k" && m.control && !m.shift && !m.alt {
                    cx.stop_propagation();
                    this.open_snippets(window, cx);
                }
            }))
            // Enter sends; with Shift (or Ctrl) it makes a line.
            .capture_action(cx.listener(|this, e: &Enter, window, cx| {
                if !e.shift && !e.secondary {
                    cx.stop_propagation();
                    this.send_command_pane(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.command_history_key(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                if this.command_history_key(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(nodes)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(MONO)
                    .text_size(px(12.5))
                    .child(Textarea::new(&pane.input).appearance(false).bordered(false)),
            )
            .child(snippets)
            .child(history)
            .child(run);
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .p(px(8.0))
                .child(bar)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::shell::root::Root;
    use crate::shell::root::test_support::{modal_count, press_and_release, root_window};

    const LOCAL: &str = "sess_local_default";

    /// A window with `n` local shells, all connected.
    fn window_with(n: usize, cx: &mut TestAppContext) -> (Entity<Root>, Entity<NexusView>, &mut VisualTestContext) {
        let (root, cx) = root_window(cx);
        // Real sessions run on the workspace's own threads.
        cx.executor().allow_parking();
        let view = root.read_with(cx, |r, _| r.nexus().clone());
        for _ in 0..n {
            view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).expect("a local shell opens");
            cx.run_until_parked();
        }
        wait(cx, "the shells", |cx| view.read_with(cx, |v, _| v.command_targets().len() == n));
        (root, view, cx)
    }

    fn wait(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
        for _ in 0..400 {
            cx.run_until_parked();
            if f(cx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
            cx.executor().advance_clock(Duration::from_millis(50));
        }
        panic!("timed out waiting for {what}");
    }

    fn open(cx: &mut VisualTestContext) {
        cx.simulate_keystrokes("ctrl-shift-space");
        cx.run_until_parked();
    }

    fn type_in(view: &Entity<NexusView>, text: &str, cx: &mut VisualTestContext) {
        view.update_in(cx, |v, window, cx| v.set_command_text(text.to_string(), window, cx));
        cx.run_until_parked();
    }

    fn text(view: &Entity<NexusView>, cx: &mut VisualTestContext) -> String {
        view.read_with(cx, |v, cx| v.command_text(cx))
    }

    fn sent(view: &Entity<NexusView>, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |v, _| v.history.entries().to_vec())
    }

    fn close(root: &Entity<Root>, view: &Entity<NexusView>, cx: &mut VisualTestContext) {
        view.update(cx, |v, cx| v.close_all(cx));
        cx.run_until_parked();
        assert_eq!(root.read_with(cx, |r, _| r.workspace().open_sessions().len()), 0);
    }

    #[gpui::test]
    fn a_group_target_sends_only_to_its_tabs(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.executor().allow_parking();
        let view = root.read_with(cx, |r, _| r.nexus().clone());
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        for id in ["loc_a", "loc_b"] {
            let mut p = nexus_core::sessions::model::SessionProfile::new(id.into(), id.into(), chrono::Local::now().naive_local());
            p.protocol = nexus_core::sessions::model::SessionProtocol::Local;
            ws.sessions().lock().unwrap().create_session(p).unwrap();
            view.update(cx, |v, cx| v.open_profile(id, cx)).expect("the shell opens");
            cx.run_until_parked();
        }
        wait(cx, "the shells", |cx| view.read_with(cx, |v, _| v.command_targets().len() == 2));
        let g = ws.apply_group_ops(&[nexus_core::groups::GroupOp::Create { name: "G".into(), sessions: vec!["loc_a".into()] }]).unwrap()[0].clone();
        view.update(cx, |v, _| v.selection.pick_group(&g));
        let first = view.read_with(cx, |v, _| v.tabs().left()[0].session);
        assert_eq!(view.read_with(cx, |v, _| v.command_targets()), [first]);
        close(&root, &view, cx);
    }

    /// Local shells `ids`, connected, one tab each.
    fn shells<'a>(ids: &[&str], cx: &'a mut TestAppContext) -> (Entity<Root>, Entity<NexusView>, nexus_core::workspace::Workspace, &'a mut VisualTestContext) {
        let (root, cx) = root_window(cx);
        cx.executor().allow_parking();
        let view = root.read_with(cx, |r, _| r.nexus().clone());
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        for id in ids {
            let mut p = nexus_core::sessions::model::SessionProfile::new(id.to_string(), id.to_string(), chrono::Local::now().naive_local());
            p.protocol = nexus_core::sessions::model::SessionProtocol::Local;
            ws.sessions().lock().unwrap().create_session(p).unwrap();
            view.update(cx, |v, cx| v.open_profile(id, cx)).expect("the shell opens");
            cx.run_until_parked();
        }
        wait(cx, "the shells", |cx| view.read_with(cx, |v, _| v.command_targets().len() == ids.len()));
        (root, view, ws, cx)
    }

    fn new_group(ws: &nexus_core::workspace::Workspace, name: &str, members: &[&str]) -> String {
        let sessions = members.iter().map(|s| s.to_string()).collect();
        ws.apply_group_ops(&[nexus_core::groups::GroupOp::Create { name: name.into(), sessions }]).unwrap()[0].clone()
    }

    fn press(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn ticking_two_groups_sends_to_their_union_once(cx: &mut TestAppContext) {
        let (root, view, ws, cx) = shells(&["la", "lb", "lc"], cx);
        new_group(&ws, "G1", &["la", "lb"]);
        new_group(&ws, "G2", &["lb", "lc"]);
        open(cx);
        press("command-nodes", cx);
        press("command-group-0", cx);
        assert!(cx.debug_bounds("command-all").is_some(), "the picker stays open");
        press("command-group-1", cx);
        assert_eq!(view.read_with(cx, |v, _| v.selection.target()), BroadcastTarget::Groups);
        let all: Vec<SessionId> = view.read_with(cx, |v, _| v.tabs().left().iter().map(|t| t.session).collect());
        assert_eq!(view.read_with(cx, |v, _| v.command_targets()), all, "each tab once, strip order");
        close(&root, &view, cx);
    }

    #[gpui::test]
    fn the_nodes_button_names_the_groups(cx: &mut TestAppContext) {
        let (root, view, ws, cx) = shells(&["la"], cx);
        let (g1, g2) = (new_group(&ws, "G1", &["la"]), new_group(&ws, "G2", &[]));
        assert_eq!(view.read_with(cx, |v, _| v.nodes_label()), None);
        view.update(cx, |v, _| v.selection.toggle_group(&g1));
        assert_eq!(view.read_with(cx, |v, _| v.nodes_label()).as_deref(), Some("group G1"));
        view.update(cx, |v, _| v.selection.toggle_group(&g2));
        assert_eq!(view.read_with(cx, |v, _| v.nodes_label()).as_deref(), Some("2 groups"));
        close(&root, &view, cx);
    }

    #[gpui::test]
    fn opening_the_picker_reads_the_groups_again(cx: &mut TestAppContext) {
        let (root, view, ws, cx) = shells(&["la", "lb"], cx);
        let g = new_group(&ws, "G", &["la", "lb"]);
        view.update(cx, |v, _| v.selection.pick_group(&g));
        // Another PC takes `lb` out of G.
        let folder = ws.groups().lock().unwrap().folder().to_path_buf();
        let mut other = nexus_core::groups::Groups::load(&folder);
        other.apply(&[nexus_core::groups::GroupOp::RemoveMembers { id: g, sessions: vec!["lb".into()] }]).unwrap();
        open(cx);
        press("command-nodes", cx);
        let first = view.read_with(cx, |v, _| v.tabs().left()[0].session);
        assert_eq!(view.read_with(cx, |v, _| v.command_targets()), [first]);
        close(&root, &view, cx);
    }

    #[gpui::test]
    fn a_synced_cell_follows_the_group_target(cx: &mut TestAppContext) {
        let (root, view, ws, cx) = shells(&["la", "lb"], cx);
        let g = new_group(&ws, "G", &["lb"]);
        view.update(cx, |v, _| v.selection.pick_group(&g));
        let second = view.read_with(cx, |v, _| v.tabs().left()[1].session);
        assert_eq!(view.read_with(cx, |v, _| v.synced_sessions()), [second]);
        close(&root, &view, cx);
    }

    #[gpui::test]
    fn ctrl_shift_space_shows_and_hides_the_pane(cx: &mut TestAppContext) {
        let (root, view, cx) = window_with(1, cx);
        open(cx);
        assert!(cx.debug_bounds("command-pane").is_some());
        cx.simulate_input("ab");
        assert_eq!(text(&view, cx), "ab", "the box has the keyboard");
        open(cx);
        assert!(cx.debug_bounds("command-pane").is_none());
        close(&root, &view, cx);
    }

    #[gpui::test]
    fn enter_sends_to_every_tab_and_clears_the_box(cx: &mut TestAppContext) {
        let (root, view, cx) = window_with(2, cx);
        open(cx);
        let workspace = view.read_with(cx, |v, _| v.workspace().clone());
        let mut outputs: Vec<_> =
            view.read_with(cx, |v, _| v.command_targets()).into_iter().map(|id| workspace.subscribe_output(id).unwrap()).collect();
        type_in(&view, "echo bcast-ok", cx);
        press_and_release(cx, "enter");
        assert_eq!(sent(&view, cx), ["echo bcast-ok"]);
        let mut seen = vec![String::new(); outputs.len()];
        wait(cx, "the line in both shells", |_| {
            for (seen, output) in seen.iter_mut().zip(&mut outputs) {
                while let Ok(chunk) = output.try_recv() {
                    seen.push_str(&chunk);
                }
            }
            seen.iter().all(|s| s.contains("bcast-ok"))
        });
        wait(cx, "the box to clear", |cx| text(&view, cx).is_empty());
        close(&root, &view, cx);
    }

    #[gpui::test]
    fn shift_enter_makes_a_line_and_up_and_down_walk_the_history(cx: &mut TestAppContext) {
        let (root, view, cx) = window_with(1, cx);
        open(cx);
        cx.simulate_input("one");
        press_and_release(cx, "shift-enter");
        cx.simulate_input("two");
        assert_eq!(text(&view, cx), "one\ntwo");
        assert!(sent(&view, cx).is_empty());
        press_and_release(cx, "enter");
        wait(cx, "the send to end", |cx| view.read_with(cx, |v, _| v.sending.is_none()));
        type_in(&view, "dra", cx);
        press_and_release(cx, "up");
        assert_eq!(text(&view, cx), "one\ntwo");
        press_and_release(cx, "down");
        assert_eq!(text(&view, cx), "dra");
        close(&root, &view, cx);
    }

    #[gpui::test]
    fn unsplitting_a_right_pane_target_is_all_nodes_again(cx: &mut TestAppContext) {
        let (root, view, cx) = window_with(1, cx);
        view.update(cx, |v, cx| {
            v.toggle_split(cx);
            v.open_profile_in(LOCAL, Pane::Right, cx);
        });
        cx.run_until_parked();
        view.update(cx, |v, cx| {
            let (left, right) = (ids(v.tabs().left()), ids(v.tabs().right()));
            v.selection.toggle(left[0], &TabSets { left: &left, right: &right, grouped: &[] });
            assert_eq!(v.selection.target(), BroadcastTarget::Right);
            v.toggle_split(cx);
        });
        assert_eq!(view.read_with(cx, |v, _| (v.selection.target(), v.command_picked().len())), (BroadcastTarget::All, 2));
        close(&root, &view, cx);
    }

    #[gpui::test]
    fn the_nodes_button_opens_and_closes_the_picker(cx: &mut TestAppContext) {
        let (root, view, cx) = window_with(1, cx);
        open(cx);
        for shown in [true, false] {
            let button = cx.debug_bounds("command-nodes").expect("the button").center();
            cx.simulate_click(button, gpui::Modifiers::default());
            cx.run_until_parked();
            assert_eq!(cx.debug_bounds("command-all").is_some(), shown);
        }
        close(&root, &view, cx);
    }

    /// `echo halt` matches the pattern of `halt` and does no harm.
    #[gpui::test]
    fn a_destructive_line_is_asked_about_and_cancel_sends_nothing(cx: &mut TestAppContext) {
        let (root, view, cx) = window_with(1, cx);
        open(cx);
        type_in(&view, "echo halt", cx);
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 1);
        press_and_release(cx, "escape");
        assert_eq!(modal_count(&root, cx), 0);
        assert!(sent(&view, cx).is_empty());
        assert_eq!(text(&view, cx), "echo halt");
        close(&root, &view, cx);
    }

    #[gpui::test]
    fn with_no_node_picked_nothing_is_sent_and_closing_the_tabs_hides_the_pane(cx: &mut TestAppContext) {
        let (root, view, cx) = window_with(2, cx);
        open(cx);
        view.update_in(cx, |v, window, cx| v.set_picker(true, window, cx));
        cx.run_until_parked();
        let none = cx.debug_bounds("command-none").expect("the picker").center();
        cx.simulate_click(none, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.command_targets().is_empty()));
        type_in(&view, "echo x", cx);
        press_and_release(cx, "enter");
        assert!(sent(&view, cx).is_empty());
        close(&root, &view, cx);
        assert!(!view.read_with(cx, |v, _| v.command_pane_visible()));
        assert_eq!(view.read_with(cx, |v, _| v.selection.target()), BroadcastTarget::All);
    }
}
