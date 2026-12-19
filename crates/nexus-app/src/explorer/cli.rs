//! The terminals beside a pane (`ExplorerCliController` and `explorer_cli_pane.dart`
//! of commit eec7d17). One set per File Explorer tab; hiding the terminal keeps
//! the sessions running. They are the workspace's explorer shells: not tabs of
//! the Nexus page.

use gpui::{AppContext, Context, Entity, Pixels, Point, Window};
use nexus_core::files::NodeTarget;
use nexus_core::workspace::{SessionId, Workspace, WorkspaceEvent};

use crate::explorer::model::{Side, Tab};
use crate::explorer::page::{ExplorerPage, Tone};
use crate::terminal::view::{TerminalEvent, TerminalView};
use crate::widgets::menu::show_popup_menu;

/// Dart's `_refuseWhileCli`.
pub const REFUSED: &str = "The other pane is a terminal. Click Files there first.";

/// One terminal tab.
pub struct CliTab {
    pub id: SessionId,
    pub view: Entity<TerminalView>,
    /// The node and folder it was opened for (Dart's `_key`): the same pair
    /// brings this tab forward instead of making another.
    pub opened_for: String,
    pub target: NodeTarget,
    pub dir: String,
    pub label: String,
}

/// The terminals of a File Explorer tab.
pub struct Cli {
    pub tabs: Vec<CliTab>,
    pub active: usize,
    /// The terminal is on screen, in place of the pane of `side`.
    pub shown: bool,
    /// The side the terminal is on, or was on when last shown.
    pub side: Side,
}

impl Cli {
    pub fn new() -> Cli {
        Cli { tabs: Vec::new(), active: 0, shown: false, side: Side::Right }
    }
}

impl Default for Cli {
    fn default() -> Self {
        Cli::new()
    }
}

fn key_of(target: &NodeTarget, dir: &str) -> String {
    let node = match target {
        NodeTarget::Local => "local".to_string(),
        NodeTarget::Ssh { session_id, spec, .. } => {
            format!("{}|{}@{}:{}", session_id.clone().unwrap_or_default(), spec.target.username, spec.target.host, spec.target.port)
        }
    };
    format!("{node}|{dir}")
}

fn label_of(dir: &str) -> String {
    dir.split(['/', '\\']).rfind(|s| !s.is_empty()).unwrap_or(dir).to_string()
}

impl ExplorerPage {
    /// The CLI button of `side` (`_openCli`): the pane becomes a terminal at
    /// the folder of the pane beside it, which stays on screen and becomes
    /// the active one.
    pub fn open_cli(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let files = side.other();
        let (target, dir) = {
            let pane = self.tab().pane(files);
            (pane.target.clone(), pane.path.clone())
        };
        let key = key_of(&target, &dir);
        let tab = self.tab_mut();
        tab.dual = true;
        tab.active = files;
        tab.cli.side = side;
        tab.cli.shown = true;
        match tab.cli.tabs.iter().position(|t| t.opened_for == key) {
            Some(index) => tab.cli.active = index,
            None => self.cli_add(target, dir, None, None, window, cx),
        }
        if self.tab().cli.tabs.is_empty() {
            self.tab_mut().cli.shown = false;
        }
        self.focus_terminal(window, cx);
        cx.notify();
    }

    /// A terminal for `dir` of `target`, at `at` (at the end by default).
    fn cli_add(&mut self, target: NodeTarget, dir: String, at: Option<usize>, label: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let id = match self.workspace.open_explorer_shell(&target, &dir, (80, 24)) {
            Ok(id) => id,
            Err(e) => return self.set_status(format!("Could not open a terminal: {e}"), Tone::Error, cx),
        };
        let workspace = self.workspace.clone();
        let view = cx.new(|cx| TerminalView::new(workspace, id, window, cx));
        cx.subscribe_in(&view, window, move |this, _, event: &TerminalEvent, window, cx| match event {
            // Its menu has no such entry.
            TerminalEvent::ToggleFullscreen => {}
            // The banner's or the end screen's `Close Tab`.
            TerminalEvent::CloseTab => this.cli_close_session(id, window, cx),
            TerminalEvent::LogChanged => cx.notify(),
        })
        .detach();
        let label = label.unwrap_or_else(|| label_of(&dir));
        let opened_for = key_of(&target, &dir);
        let cli = &mut self.tab_mut().cli;
        let index = at.unwrap_or(cli.tabs.len()).min(cli.tabs.len());
        cli.tabs.insert(index, CliTab { id, view, opened_for, target, dir, label });
        cli.active = index;
        cx.notify();
    }

    /// `+` of the strip: a new terminal in the folder of the file pane.
    pub(super) fn cli_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.tab().cli.side.other();
        let (target, dir) = {
            let pane = self.tab().pane(files);
            (pane.target.clone(), pane.path.clone())
        };
        self.cli_add(target, dir, None, None, window, cx);
        self.focus_terminal(window, cx);
    }

    pub(super) fn cli_duplicate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.tab().cli.tabs.get(index) else { return };
        let (target, dir) = (source.target.clone(), source.dir.clone());
        let label = format!("{} ({})", source.label, self.tab().cli.tabs.len() + 1);
        self.cli_add(target, dir, Some(index + 1), Some(label), window, cx);
        self.focus_terminal(window, cx);
    }

    pub(super) fn cli_select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cli = &mut self.tab_mut().cli;
        if index < cli.tabs.len() {
            cli.active = index;
            cx.notify();
        }
        self.focus_terminal(window, cx);
    }

    /// `Ctrl+T` / `Ctrl+Tab` (and with `Shift`) step through the terminals.
    pub(super) fn cli_step(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tab().cli.tabs.len() as i32;
        if count == 0 {
            return;
        }
        let next = (self.tab().cli.active as i32 + delta).rem_euclid(count) as usize;
        self.cli_select(next, window, cx);
    }

    /// Closes the terminal at `index` (`close`): its session ends with it.
    pub(super) fn cli_close(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.tab().cli.tabs.get(index).map(|t| t.id) else { return };
        self.cli_close_session(id, window, cx);
    }

    fn cli_close_session(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let keyboard = self.cli_has_keyboard(window, cx);
        if self.remove_cli(id, cx) {
            self.workspace.close_session(id);
            if keyboard && self.tab().cli.shown {
                self.focus_terminal(window, cx);
            }
        }
    }

    /// Forgets the terminal of session `id`, wherever it is. With none left,
    /// the file pane comes back. False when it is not one of ours.
    fn remove_cli(&mut self, id: SessionId, cx: &mut Context<Self>) -> bool {
        let current = self.active;
        let keyboard = self.cli_keyboard;
        let Some((position, index)) = self.tabs.iter().enumerate().find_map(|(p, t)| t.cli.tabs.iter().position(|c| c.id == id).map(|i| (p, i))) else {
            return false;
        };
        let cli = &mut self.tabs[position].cli;
        cli.tabs.remove(index);
        if index < cli.active || cli.active >= cli.tabs.len() {
            cli.active = cli.active.saturating_sub(1);
        }
        if cli.tabs.is_empty() && cli.shown {
            cli.shown = false;
            // A terminal of a tab behind this one must not take the keyboard from where it is.
            if position == current {
                self.refocus_files = true;
            }
        } else if cli.shown && position == current && keyboard {
            // The terminal that had the keyboard is gone: another takes it.
            self.refocus_terminal = true;
        }
        cx.notify();
        true
    }

    /// `Files`: the file pane comes back; the terminals run on.
    pub(super) fn show_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_mut().cli.shown = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Gives the keyboard to the active terminal once it is drawn.
    pub(super) fn focus_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let _ = this.update(cx, |page, cx| {
                let cli = &page.tab().cli;
                if let Some(tab) = cli.tabs.get(cli.active).filter(|_| cli.shown) {
                    let handle = tab.view.read(cx).focus_handle().clone();
                    window.focus(&handle, cx);
                }
            });
        });
    }

    /// Whether the terminal shown has the keyboard (`isCliFocused`).
    pub(super) fn cli_has_keyboard(&self, window: &Window, cx: &gpui::App) -> bool {
        let cli = &self.tab().cli;
        cli.shown && cli.tabs.get(cli.active).is_some_and(|t| t.view.read(cx).focus_handle().contains_focused(window, cx))
    }

    /// `_refuseWhileCli`: what needs the folder of the other pane cannot be
    /// done while that pane is a terminal.
    pub(super) fn refuse_while_cli(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.tab().cli.shown {
            return false;
        }
        self.set_status(REFUSED, Tone::Error, cx);
        true
    }

    /// The right button on a terminal tab.
    pub(super) fn cli_tab_menu(&mut self, index: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items = vec![
            self.menu_item(cx, "Duplicate", None, None, true, move |this, window, cx| this.cli_duplicate(index, window, cx)),
            self.menu_item(cx, "Close", None, None, true, move |this, window, cx| this.cli_close(index, window, cx)),
        ];
        show_popup_menu(window, cx, at, items);
    }

    /// What the workspace says of the terminals: one that ended takes its tab
    /// with it, and the dot of a tab follows its connection.
    pub(super) fn shell_event(&mut self, event: WorkspaceEvent, cx: &mut Context<Self>) {
        match event {
            WorkspaceEvent::Closed { id } => {
                self.remove_cli(id, cx);
            }
            WorkspaceEvent::StateChanged { id, .. } if self.tabs.iter().any(|t| t.cli.tabs.iter().any(|c| c.id == id)) => {
                cx.notify();
            }
            _ => {}
        }
    }

    /// Only the terminal on screen is a foreground one.
    pub(super) fn sync_cli(&mut self, cx: &mut Context<Self>) {
        let current = self.active;
        for (index, tab) in self.tabs.iter().enumerate() {
            for (i, cli) in tab.cli.tabs.iter().enumerate() {
                let visible = index == current && tab.cli.shown && i == tab.cli.active;
                cli.view.update(cx, |view, _| view.set_active(visible));
            }
        }
    }

    /// The sessions of a File Explorer tab that goes away.
    pub(super) fn close_shells_of(workspace: &Workspace, tab: &Tab) {
        for cli in &tab.cli.tabs {
            workspace.close_session(cli.id);
        }
    }
}
