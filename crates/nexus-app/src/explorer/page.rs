//! The File Explorer page: its tabs, their panes, and what keys and the
//! mouse do to them (`file_explorer_view.dart` and the tab code of
//! `main_screen.dart`, commit eec7d17). The drawing is in `view.rs`.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext, Context, FocusHandle, Focusable, KeyDownEvent, Modifiers, MouseDownEvent, Pixels, Point,
    ScrollHandle, SharedString, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};
use nexus_core::files::cloud::CloudSpace;
use nexus_core::files::external::{Editor, Launcher, System};
use nexus_core::files::{FileEntry, FilesError, NodeTarget, PaneState, SortKey, normalize_remote_dir};
use nexus_core::settings::SettingsStore;
use nexus_core::workspace::Workspace;

use crate::assets::IconName;
use crate::explorer::dialogs::{AppearanceDialog, CredentialsDialog, HelpDialog, PromptDialog};
use crate::explorer::model::{Pane, Prefs, Side, Tab, dual_widths, long_label, share_after_drag, stored_password, top_for, wheel_rows};
use crate::explorer::picker::NodePicker;
use crate::shell::root::{Page, Root};
use crate::widgets::menu::{MenuButton, MenuItem, show_popup_menu};

/// How a status message is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Success,
    Error,
}

/// The pane handle being dragged: the left width the drag began with
/// plus every move since, and where the pointer last was.
pub struct Drag {
    pub accumulated: f32,
    pub last_x: f32,
}

pub struct ExplorerPage {
    pub(super) workspace: Workspace,
    /// The window's key focus, which is the root's: the root hands this
    /// page the keys it does not take itself.
    pub(super) focus: FocusHandle,
    pub(super) tabs: Vec<Tab>,
    pub(super) active: usize,
    next_tab: u64,
    /// Whether the page was shown yet. Nothing is listed before: the
    /// app starts on another page.
    started: bool,
    pub(super) prefs: Prefs,
    /// Settings writes under way. While there are any, the page's own
    /// values stand; after them, the stored ones do.
    pending_saves: usize,
    save: Option<Task<()>>,
    pub(super) hovered_tab: Option<u64>,
    pub(super) strip_width: Rc<Cell<f32>>,
    /// The width the panes share, known once they were drawn.
    pub(super) area_width: Rc<Cell<f32>>,
    pub(super) status: Option<(SharedString, Tone)>,
    status_timer: Option<Task<()>>,
    pub(super) drag: Option<Drag>,
    pub(super) divider_hover: bool,
    _transfers: Task<()>,
    /// What the workspace says of the terminals beside the panes.
    _shells: Task<()>,
    /// The keyboard goes back to the files when the page is drawn next (the
    /// terminal that had it is gone).
    pub(super) refocus_files: bool,
    /// Another terminal takes the keyboard when the page is drawn next (the one that had it ended).
    pub(super) refocus_terminal: bool,
    /// Whether a terminal had the keyboard when the page was last drawn.
    pub(super) cli_keyboard: bool,
    /// Downloads for the clipboard: what each is to put there.
    pub(super) clipboard_jobs: std::collections::HashMap<u64, Vec<std::path::PathBuf>>,
    /// What was cut on a node, until it is pasted.
    pub(super) node_cut: Option<crate::explorer::clipboard::NodeCut>,
    /// Starts the programs files are opened with.
    pub(super) launcher: Arc<dyn Launcher>,
    /// Which of the editors the menus offer are installed, once looked for.
    pub(super) editors: HashMap<Editor, bool>,
    /// The file picked with "Select for Compare"; it stays picked across
    /// folders, panes and nodes until another pick replaces it.
    pub(super) compare_mark: Option<crate::explorer::compare::CompareFile>,
    /// The compress or extract that is running; only one runs at a time.
    pub(super) archive: Option<crate::explorer::archive::ArchiveRun>,
    pub(super) archive_seq: u64,
    /// What the folders hold, for the Size column.
    pub(super) sizes: crate::explorer::sizes::FolderSizes,
    /// What the sidebar beside a single pane shows.
    pub(super) places: crate::explorer::places::Places,
}

/// Runs `f` on the root view once the current update is over: the page is
/// often reached from inside one, and the root cannot be entered twice.
fn with_root(window: &mut Window, cx: &mut gpui::App, f: impl FnOnce(&mut Root, &mut Window, &mut Context<Root>) + 'static) {
    window.defer(cx, move |window, cx| {
        if let Some(Some(root)) = window.root::<Root>() {
            root.update(cx, |root, cx| f(root, window, cx));
        }
    });
}

impl ExplorerPage {
    pub fn new(workspace: Workspace, focus: FocusHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefs = {
            let settings = workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            Prefs::read(settings.get())
        };
        let mut events = workspace.subscribe_transfers();
        let transfers = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                if this.update(cx, |page, cx| page.on_transfer_event(event, cx)).is_err() {
                    break;
                }
            }
        });
        let mut shell_events = workspace.subscribe();
        let shells = cx.spawn(async move |this, cx| {
            while let Some(event) = shell_events.recv().await {
                if this.update(cx, |page, cx| page.shell_event(event, cx)).is_err() {
                    break;
                }
            }
        });
        let mut page = ExplorerPage {
            workspace,
            focus,
            tabs: Vec::new(),
            active: 0,
            next_tab: 0,
            started: false,
            prefs,
            pending_saves: 0,
            save: None,
            hovered_tab: None,
            strip_width: Rc::new(Cell::new(0.0)),
            area_width: Rc::new(Cell::new(0.0)),
            status: None,
            status_timer: None,
            drag: None,
            divider_hover: false,
            _transfers: transfers,
            _shells: shells,
            refocus_files: false,
            refocus_terminal: false,
            cli_keyboard: false,
            clipboard_jobs: Default::default(),
            node_cut: None,
            launcher: Arc::new(System),
            editors: HashMap::new(),
            compare_mark: None,
            archive: None,
            archive_seq: 0,
            sizes: Default::default(),
            places: Default::default(),
        };
        page.add_tab(NodeTarget::Local, window, cx);
        page
    }

    // ---- tabs ----

    pub(super) fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub(super) fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    pub(super) fn tab_by_id(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    fn new_pane(&mut self, tab: u64, side: Side, target: NodeTarget, window: &mut Window, cx: &mut Context<Self>) -> Pane {
        let filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Type to filter... [Esc to clear, Enter to open]"));
        let changes = cx.subscribe_in(&filter_input, window, move |this: &mut Self, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value();
                this.filter_typed(tab, side, &text, cx);
            }
        });
        let path = target.start_dir(&self.workspace.default_local_dir());
        Pane {
            busy: false,
            focus_name: None,
            announce: !target.is_local(),
            target,
            path,
            state: PaneState::new(),
            loading: false,
            sized: false,
            error: None,
            seq: 0,
            load: None,
            top: 0,
            body_height: Rc::new(Cell::new(0.0)),
            crumb_scroll: ScrollHandle::new(),
            last_click: None,
            filter_input,
            _filter_changes: changes,
        }
    }

    /// The node of the right pane of the tab in front.
    #[cfg(test)]
    pub(crate) fn front_target(&self) -> NodeTarget {
        self.tab().pane(Side::Right).target.clone()
    }

    /// A new tab: this computer on the left and `right` on the right, both
    /// panes shown. It becomes the tab in front.
    pub fn add_tab(&mut self, right: NodeTarget, window: &mut Window, cx: &mut Context<Self>) {
        self.add_tab_at(right, None, window, cx);
    }

    /// [`Self::add_tab`] with the right pane in the folder `start`: a drive
    /// that was picked. That pane is then the active one.
    fn add_tab_at(&mut self, right: NodeTarget, start: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_tab;
        self.next_tab += 1;
        let active = if right.is_local() && start.is_none() { Side::Left } else { Side::Right };
        let mut panes = [
            self.new_pane(id, Side::Left, NodeTarget::Local, window, cx),
            self.new_pane(id, Side::Right, right.clone(), window, cx),
        ];
        if let Some(start) = start {
            panes[1].path = start;
        }
        self.tabs.push(Tab { id, panes, active, dual: true, share: 0.5, named_for: right, cli: crate::explorer::cli::Cli::new() });
        self.active = self.tabs.len() - 1;
        if self.started {
            self.load(id, Side::Left, cx);
            self.load(id, Side::Right, cx);
        }
        cx.notify();
    }

    /// The page came in sight. The first time, its panes are listed.
    pub fn shown(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        let tabs: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        for tab in tabs {
            self.load(tab, Side::Left, cx);
            self.load(tab, Side::Right, cx);
        }
        self.probe_editors(cx);
    }

    pub fn select_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.tabs.len() && index != self.active {
            self.active = index;
            cx.notify();
        }
    }

    /// Ctrl+Tab and Ctrl+Shift+Tab: round the tabs; one tab stays.
    pub fn step_tab(&mut self, delta: i64, cx: &mut Context<Self>) {
        let n = self.tabs.len() as i64;
        if n > 1 {
            self.active = (self.active as i64 + delta).rem_euclid(n) as usize;
            cx.notify();
        }
    }

    /// Closes a tab. The last one is replaced by a new local tab.
    pub fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let removed = self.tabs.remove(index);
        Self::close_shells_of(&self.workspace, &removed);
        if self.tabs.is_empty() {
            self.add_tab(NodeTarget::Local, window, cx);
            return;
        }
        if index < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        cx.notify();
    }

    pub fn close_other_tabs(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.tabs.len() {
            let keep = self.tabs.remove(index);
            for gone in &self.tabs {
                Self::close_shells_of(&self.workspace, gone);
            }
            self.tabs = vec![keep];
            self.active = 0;
            cx.notify();
        }
    }

    pub fn close_all_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for gone in &self.tabs {
            Self::close_shells_of(&self.workspace, gone);
        }
        self.tabs.clear();
        self.add_tab(NodeTarget::Local, window, cx);
    }

    pub(super) fn tab_menu(&mut self, index: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let item = |label: &'static str,
                    shortcut: Option<&'static str>,
                    enabled: bool,
                    danger: bool,
                    run: fn(&mut Self, usize, &mut Window, &mut Context<Self>)| {
            let this = this.clone();
            MenuItem::Action {
                label: label.into(),
                icon: None,
                shortcut,
                enabled,
                danger,
                on_click: Rc::new(move |window, cx| {
                    let _ = this.update(cx, |this, cx| run(this, index, window, cx));
                }),
            }
        };
        let items = vec![
            item("New Tab", Some("Ctrl+T"), true, false, |this, _, window, cx| this.pick_for_new_tab(window, cx)),
            item("Close Tab", Some("Ctrl+W"), true, false, |this, i, window, cx| this.close_tab(i, window, cx)),
            item("Close Other Tabs", None, self.tabs.len() > 1, false, |this, i, _, cx| this.close_other_tabs(i, cx)),
            MenuItem::Divider,
            item("Close All Tabs", None, true, true, |this, _, window, cx| this.close_all_tabs(window, cx)),
        ];
        show_popup_menu(window, cx, at, items);
    }

    // ---- settings ----

    /// Takes the stored settings when nothing of the page's own is on its
    /// way to them: another window of the settings, or a write that the
    /// store refused.
    pub(super) fn sync_prefs(&mut self) {
        if self.pending_saves > 0 {
            return;
        }
        let stored = {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            Prefs::read(settings.get())
        };
        if stored != self.prefs {
            let resort = stored.sort != self.prefs.sort;
            self.prefs = stored;
            if resort {
                self.resort_all();
            }
        }
    }

    fn resort_all(&mut self) {
        let (key, descending) = self.prefs.sort;
        for tab in &mut self.tabs {
            for pane in &mut tab.panes {
                pane.state.resort(key, descending);
            }
        }
        if key == SortKey::Size {
            self.order_folders();
        }
    }

    /// Shows `prefs` at once and writes them, one write after another.
    pub fn set_prefs(&mut self, prefs: Prefs, cx: &mut Context<Self>) {
        if prefs == self.prefs {
            return;
        }
        let resort = prefs.sort != self.prefs.sort;
        self.prefs = prefs;
        if resort {
            self.resort_all();
        }
        let store = self.workspace.settings();
        let before = self.save.take();
        self.pending_saves += 1;
        self.save = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            cx.background_executor()
                .spawn(async move {
                    // A store that failed to load is read-only; its banner says so.
                    let _ = SettingsStore::update_blocking(&store, move |s| prefs.write(s));
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pending_saves -= 1;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn prefs(&self) -> Prefs {
        self.prefs
    }

    /// A click on a column head: a new column starts ascending, the same
    /// one turns round.
    pub(super) fn sort_by(&mut self, key: SortKey, cx: &mut Context<Self>) {
        let (now, descending) = self.prefs.sort;
        let descending = now == key && !descending;
        self.set_prefs(Prefs { sort: (key, descending), ..self.prefs }, cx);
        let way = if descending { "descending" } else { "ascending" };
        self.set_status(format!("Sorted by {}, {way}.", key.label().to_lowercase()), Tone::Info, cx);
    }

    pub(super) fn zoom(&mut self, larger: bool, cx: &mut Context<Self>) {
        let density = if larger { self.prefs.density.larger() } else { self.prefs.density.smaller() };
        self.set_prefs(Prefs { density, ..self.prefs }, cx);
    }

    // ---- status ----

    /// Shows a message in the status bar; it goes after 4 s (an error
    /// after 8 s), or when the next one comes.
    pub(super) fn set_status(&mut self, text: impl Into<SharedString>, tone: Tone, cx: &mut Context<Self>) {
        self.status = Some((text.into(), tone));
        let wait = Duration::from_secs(if tone == Tone::Error { 8 } else { 4 });
        self.status_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                this.status = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    // ---- loading ----

    /// Lists the pane's folder. A listing already on its way is dropped.
    pub(super) fn load(&mut self, tab: u64, side: Side, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        let Some(pane) = self.tab_by_id(tab).map(|t| t.pane_mut(side)) else { return };
        pane.seq += 1;
        pane.loading = true;
        pane.error = None;
        let (seq, target, path) = (pane.seq, pane.target.clone(), pane.path.clone());
        let announce = pane.announce.then(|| format!("Connecting to {}...", target.label()));
        pane.load = Some(cx.spawn(async move |this, cx| {
            let result = workspace.list_dir(&target, &path).await;
            let (result, sized) = cx
                .background_spawn(async move {
                    if let Ok(entries) = &result {
                        nexus_core::files::file_type::warm(entries);
                    }
                    let sized = result.is_ok() && target.is_local() && !nexus_core::files::folder_size::on_network(&path);
                    (result, sized)
                })
                .await;
            let _ = this.update(cx, |this, cx| this.loaded(tab, side, seq, result, sized, cx));
        }));
        if let Some(text) = announce {
            self.set_status(text, Tone::Info, cx);
        }
        cx.notify();
    }

    /// `sized`: its folders can be counted for the Size column.
    fn loaded(&mut self, tab: u64, side: Side, seq: u64, mut result: Result<Vec<FileEntry>, FilesError>, sized: bool, cx: &mut Context<Self>) {
        let (key, descending) = self.prefs.sort;
        let row = self.prefs.density.row_height();
        let Some(pane) = self.tab_by_id(tab).map(|t| t.pane(side)).filter(|pane| pane.seq == seq) else { return };
        if sized {
            let dir = pane.path.clone();
            self.sizes.listed(&dir, Instant::now());
            if key == SortKey::Size
                && let Ok(entries) = &mut result
            {
                self.sizes.fill(entries);
            }
        }
        let Some(pane) = self.tab_by_id(tab).map(|t| t.pane_mut(side)) else { return };
        pane.loading = false;
        pane.load = None;
        pane.sized = sized;
        match result {
            Ok(entries) => {
                pane.state.set_entries(entries, key, descending);
                pane.error = None;
                if let Some((wanted, name)) = pane.focus_name.take()
                    && wanted == seq
                {
                    pane.state.move_to_name(&name);
                    let rows = (pane.body_height.get() / row).floor() as usize;
                    pane.top = top_for(pane.top, pane.state.cursor(), rows, pane.state.shown().len());
                }
                if std::mem::take(&mut pane.announce) {
                    let text = format!("Connected to {}", pane.target.label());
                    self.set_status(text, Tone::Success, cx);
                }
            }
            Err(error) => {
                // The rows of the folder before are not this folder's: the
                // keys and the counts must not go on working on them.
                pane.state.set_entries(Vec::new(), key, descending);
                let text = error.to_string();
                pane.error = Some(text.clone().into());
                self.set_status(format!("Error loading path: {text}"), Tone::Error, cx);
            }
        }
        cx.notify();
    }

    /// Lists the folder again, and counts what its folders hold again.
    pub(super) fn refresh(&mut self, side: Side, cx: &mut Context<Self>) {
        let tab = self.tab();
        let (tab, pane) = (tab.id, tab.pane(side));
        if pane.target.is_local() {
            let dir = pane.path.clone();
            self.sizes.touched(&dir);
            self.places.outdated();
        }
        self.load(tab, side, cx);
    }

    /// Retry on the error screen: the connection is let go and made anew.
    pub(super) fn retry(&mut self, side: Side, cx: &mut Context<Self>) {
        let pane = self.tab_mut().pane_mut(side);
        pane.announce = !pane.target.is_local();
        let target = pane.target.clone();
        self.workspace.forget_remote(&target);
        self.refresh(side, cx);
    }

    // ---- navigation ----

    pub(super) fn close_filter(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.tab_mut().pane_mut(side);
        pane.state.close_filter();
        let input = pane.filter_input.clone();
        let had_focus = input.read(cx).focus_handle(cx).is_focused(window);
        input.update(cx, |input, cx| input.set_value("", window, cx));
        if had_focus {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Enter on the cursor row: into a folder, up from `..`, or a file is
    /// opened.
    pub(super) fn open_cursor(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.tab().pane(side).state.cursor_entry().cloned() else { return };
        if entry.is_parent() {
            self.go_parent(side, cx);
        } else if entry.is_dir {
            self.close_filter(side, window, cx);
            self.go_to(side, entry.path, cx);
        } else {
            self.open_file(side, entry, window, cx);
        }
    }

    /// The pane on `path`: the cursor on the first row and nothing marked.
    /// A folder that cannot be listed still becomes the pane's path, and
    /// its error is shown.
    pub(super) fn go_to(&mut self, side: Side, path: String, cx: &mut Context<Self>) {
        let pane = self.tab_mut().pane_mut(side);
        pane.path = path;
        pane.state.reset_for_folder();
        pane.top = 0;
        let tab = self.tab().id;
        self.load(tab, side, cx);
    }

    /// The parent folder. The filter's text stays.
    pub(super) fn go_parent(&mut self, side: Side, cx: &mut Context<Self>) {
        if let Some(parent) = self.tab().pane(side).parent() {
            self.go_to(side, parent, cx);
        }
    }

    /// A crumb of the path was clicked.
    pub(super) fn crumb_clicked(&mut self, side: Side, path: String, cx: &mut Context<Self>) {
        self.activate(side, cx);
        if self.tab().pane(side).path != path {
            self.go_to(side, path, cx);
        }
    }

    /// The path typed in the dialog.
    pub fn path_typed(&mut self, tab: u64, side: Side, path: String, cx: &mut Context<Self>) {
        let Some(pane) = self.tab_by_id(tab).map(|t| t.pane_mut(side)) else { return };
        // `/var/log/` is `/var/log`: one Backspace then leaves it.
        pane.path = if pane.target.is_local() { path } else { normalize_remote_dir(&path) };
        pane.state.reset_for_folder();
        pane.top = 0;
        self.load(tab, side, cx);
    }

    /// The pane on another node, as new: its start folder, no list, no
    /// filter. The tab is named after the node, whichever pane took it.
    #[cfg(test)]
    pub fn switch_node(&mut self, tab: u64, side: Side, target: NodeTarget, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_node_at(tab, side, target, None, window, cx);
    }

    /// [`Self::switch_node`] into the folder `start` when there is one: a
    /// drive that was picked.
    fn switch_node_at(&mut self, tab: u64, side: Side, target: NodeTarget, start: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let start = start.unwrap_or_else(|| target.start_dir(&self.workspace.default_local_dir()));
        let Some(t) = self.tab_by_id(tab) else { return };
        t.named_for = target.clone();
        let pane = t.pane_mut(side);
        // Every pick is told, this computer too.
        pane.announce = true;
        pane.target = target;
        pane.path = start;
        pane.state.reset();
        pane.top = 0;
        pane.error = None;
        let input = pane.filter_input.clone();
        // The filter bar goes; the keys must not stay in its field.
        if input.read(cx).focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        input.update(cx, |input, cx| input.set_value("", window, cx));
        self.load(tab, side, cx);
    }

    /// The sync button of `side` (`_mirrorToOtherPane`): the other pane
    /// opens this pane's folder, two panes are shown, and `side` stays the
    /// active one. The other pane keeps its node unless a local folder would
    /// be shown on a node (or the reverse): then it takes this pane's.
    pub fn mirror_to_other_pane(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.tab().id;
        let (source, path) = {
            let pane = self.tab().pane(side);
            (pane.target.clone(), pane.path.clone())
        };
        let other = side.other();
        let current = self.tab().pane(other).target.clone();
        let target = nexus_core::files::mirror_target(&source, &current);
        let switched = target.is_local() != current.is_local();
        let t = self.tab_mut();
        t.dual = true;
        t.active = side;
        if switched {
            t.named_for = target.clone();
        }
        let pane = t.pane_mut(other);
        if switched {
            pane.target = target;
            // The first listing of the new node says so.
            pane.announce = true;
        }
        pane.path = path;
        pane.state.reset();
        pane.top = 0;
        pane.error = None;
        let input = pane.filter_input.clone();
        if input.read(cx).focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        input.update(cx, |input, cx| input.set_value("", window, cx));
        self.load(tab, other, cx);
        cx.notify();
    }

    /// Other credentials for the pane's node: only the pane takes them;
    /// the saved session is not written.
    pub fn use_credentials(&mut self, tab: u64, side: Side, username: &str, password: &str, cx: &mut Context<Self>) {
        let Some(pane) = self.tab_by_id(tab).map(|t| t.pane_mut(side)) else { return };
        let old = pane.target.clone();
        pane.target = old.with_credentials(username, password);
        pane.announce = true;
        self.workspace.forget_remote(&old);
        self.load(tab, side, cx);
    }

    // ---- panes ----

    pub(super) fn activate(&mut self, side: Side, cx: &mut Context<Self>) {
        if self.tab().active != side {
            self.tab_mut().active = side;
            cx.notify();
        }
    }

    pub(super) fn toggle_dual(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        tab.dual = !tab.dual;
        // Dart `_toggleDualPane`: the terminal goes too (it runs on).
        tab.cli.shown = false;
        cx.notify();
    }

    /// Keeps the cursor row of `side` in sight.
    pub(super) fn show_cursor(&mut self, side: Side) {
        let row = self.prefs.density.row_height();
        let pane = self.tab_mut().pane_mut(side);
        let rows = (pane.body_height.get() / row).floor() as usize;
        pane.top = top_for(pane.top, pane.state.cursor(), rows, pane.state.shown().len());
    }

    fn filter_typed(&mut self, tab: u64, side: Side, text: &str, cx: &mut Context<Self>) {
        let Some(pane) = self.tab_by_id(tab).map(|t| t.pane_mut(side)) else { return };
        if pane.state.filter() != text {
            pane.state.set_filter(text);
            cx.notify();
        }
    }

    pub(super) fn open_filter(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.tab_mut().pane_mut(side);
        pane.state.open_filter();
        let focus = pane.filter_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn clear_filter_clicked(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.close_filter(side, window, cx);
        window.focus(&self.focus, cx);
    }

    /// Whether a filter field has the keyboard.
    pub fn holds_focus(&self, window: &Window, cx: &gpui::App) -> bool {
        self.tabs.iter().flat_map(|t| t.panes.iter()).any(|p| p.filter_input.read(cx).focus_handle(cx).is_focused(window))
    }

    fn filter_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.tab().panes.iter().any(|p| p.filter_input.read(cx).focus_handle(cx).is_focused(window))
    }

    // ---- the divider ----

    pub(super) fn divider_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        if e.click_count >= 2 {
            self.tab_mut().share = 0.5;
            self.drag = None;
        } else {
            let (_, _, left) = dual_widths(self.area_width.get(), self.tab().share);
            self.drag = Some(Drag { accumulated: left, last_x: f32::from(e.position.x) });
        }
        cx.notify();
    }

    pub(super) fn drag_moved(&mut self, x: f32, pressed: bool, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else { return };
        if !pressed {
            self.drag = None;
            cx.notify();
            return;
        }
        drag.accumulated += x - drag.last_x;
        drag.last_x = x;
        let accumulated = drag.accumulated;
        let (total, min, _) = dual_widths(self.area_width.get(), 0.5);
        self.tab_mut().share = share_after_drag(accumulated, total, min);
        cx.notify();
    }

    pub(super) fn drag_ended(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    // ---- the mouse on the list ----

    /// A press on row `index`. The second one on the same row within half
    /// a second opens it, whatever keys are held (as Dart checks first).
    pub(super) fn row_down(&mut self, side: Side, index: usize, mods: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(side, cx);
        window.focus(&self.focus, cx);
        let now = Instant::now();
        let pane = self.tab_mut().pane_mut(side);
        let again = pane.last_click.is_some_and(|(i, at)| i == index && now.duration_since(at) < Duration::from_millis(500));
        if again {
            pane.last_click = None;
            pane.state.focus_index(index);
            self.open_cursor(side, window, cx);
            return;
        }
        pane.last_click = Some((index, now));
        if mods.control || mods.platform {
            pane.state.toggle_select_keeping_cursor(index);
        } else if mods.shift {
            pane.state.select_range_to(index);
        } else {
            pane.state.focus_index(index);
        }
        cx.notify();
    }

    /// A press on the mark cell of row `index`.
    pub(super) fn mark_down(&mut self, side: Side, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(side, cx);
        window.focus(&self.focus, cx);
        self.tab_mut().pane_mut(side).state.toggle_select(index);
        cx.notify();
    }

    /// A press below the last row.
    pub(super) fn blank_down(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(side, cx);
        window.focus(&self.focus, cx);
        let pane = self.tab_mut().pane_mut(side);
        pane.last_click = None;
        pane.state.clear_selection();
        cx.notify();
    }

    /// The wheel moves the cursor (`dy` as Flutter gives it: down is
    /// positive).
    pub(super) fn wheel(&mut self, side: Side, dy: f32, shift: bool, cx: &mut Context<Self>) {
        let rows = wheel_rows(dy);
        if rows == 0 {
            return;
        }
        let state = &mut self.tab_mut().pane_mut(side).state;
        if shift {
            state.move_cursor_extending(rows);
        } else {
            state.move_cursor(rows);
        }
        self.show_cursor(side);
        cx.notify();
    }

    pub(super) fn menu_item(
        &self,
        cx: &mut Context<Self>,
        label: impl Into<SharedString>,
        icon: Option<IconName>,
        shortcut: Option<&'static str>,
        enabled: bool,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> MenuItem {
        let this = cx.entity().downgrade();
        MenuItem::Action {
            label: label.into(),
            icon: icon.map(|i| i.file_path()),
            shortcut,
            enabled,
            danger: false,
            on_click: Rc::new(move |window, cx| {
                let _ = this.update(cx, |this, cx| run(this, window, cx));
            }),
        }
    }

    /// Cut, Copy, Rename and Delete, as buttons at the top of a row's menu.
    /// The tooltip has the key and the number of items: the names under the
    /// icons have no room for them.
    fn file_buttons(&self, side: Side, cx: &mut Context<Self>) -> MenuItem {
        let count = self.targets(side).len();
        let items = if count > 1 { format!(" {count} items") } else { String::new() };
        let button = |label: &'static str, icon: IconName, hint: String, enabled: bool, run: fn(&mut Self, Side, &mut Window, &mut Context<Self>)| {
            let this = cx.entity().downgrade();
            MenuButton {
                label: label.into(),
                icon: icon.file_path(),
                hint: hint.into(),
                enabled,
                danger: false,
                on_click: Rc::new(move |window, cx| {
                    let _ = this.update(cx, |this, cx| run(this, side, window, cx));
                }),
            }
        };
        let one = count == 1;
        let rename = if one { "Rename (R)" } else { "Rename takes one item at a time" };
        let mut delete = button("Delete", IconName::DeleteOutline, format!("Delete{items} (Del)"), true, |this, side, window, cx| {
            this.ask_delete(side, window, cx)
        });
        delete.danger = true;
        MenuItem::Buttons(vec![
            button("Cut", IconName::ContentCut, format!("Cut{items} (Ctrl+X)"), true, |this, side, _, cx| this.cut_to_clipboard(side, cx)),
            button("Copy", IconName::CopyRounded, format!("Copy{items} to Clipboard (Ctrl+C)"), true, |this, side, _, cx| {
                this.copy_to_clipboard(side, cx)
            }),
            button("Rename", IconName::EditOutlined, rename.to_string(), one, |this, side, window, cx| this.ask_rename(side, window, cx)),
            delete,
        ])
    }

    /// The right button on row `index`: the row becomes the cursor row
    /// unless it is marked, and its menu opens.
    pub(super) fn row_menu(&mut self, side: Side, index: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(items) = self.row_menu_items(side, index, cx) else { return };
        cx.notify();
        show_popup_menu(window, cx, at, items);
    }

    /// What the menu of row `index` offers.
    pub(super) fn row_menu_items(&mut self, side: Side, index: usize, cx: &mut Context<Self>) -> Option<Vec<MenuItem>> {
        self.activate(side, cx);
        let pane = self.tab_mut().pane_mut(side);
        let entry = pane.state.shown().get(index).cloned()?;
        let marked = pane.state.is_selected(&entry);
        if !marked {
            pane.state.focus_index(index);
        }
        let mut items = Vec::new();
        if !entry.is_parent() {
            items.extend([self.file_buttons(side, cx), MenuItem::Divider]);
        }
        let (open_label, open_icon) =
            if entry.is_dir { ("Open", IconName::Folder) } else { ("Open / View", IconName::InsertDriveFileOutlined) };
        let opened = entry.clone();
        items.push(self.menu_item(cx, open_label, Some(open_icon), Some("Enter"), true, move |this, window, cx| {
            // The entry itself: the pane may have been read again meanwhile.
            if opened.is_parent() {
                this.tab_mut().pane_mut(side).state.focus_index(index);
                this.open_cursor(side, window, cx);
            } else if opened.is_dir {
                this.go_to(side, opened.path.clone(), cx);
            } else {
                this.open_file(side, opened.clone(), window, cx);
            }
        }));
        if !entry.is_parent() {
            let targets = self.targets(side);
            // An editor takes files, or a folder of a node it can reach.
            let all_files = targets.iter().all(|e| !e.is_dir);
            let all_dirs = targets.iter().all(|e| e.is_dir);
            if self.tab().pane(side).target.is_local() || all_files || all_dirs {
                items.extend(self.editor_items(cx, side, targets.clone()));
            }
            let suffix = if targets.len() > 1 { format!(" ({} items)", targets.len()) } else { String::new() };
            let paths: Vec<String> = targets.iter().map(|e| e.path.clone()).collect();
            items.push(self.menu_item(cx, format!("Copy Path{suffix}"), Some(IconName::CopyOutlined), None, true, move |this, _, cx| {
                this.copy_paths(paths.clone(), cx)
            }));
            if let [one] = targets.as_slice()
                && one.is_dir
                && self.tab().pane(side).target.is_local()
            {
                let (path, pinned) = (one.path.clone(), self.is_pinned(&one.path));
                let label = if pinned { "Unpin from Sidebar" } else { "Pin to Sidebar" };
                items.push(self.menu_item(cx, label, Some(IconName::PushPinOutlined), None, true, move |this, _, cx| {
                    this.set_pin(path.clone(), !pinned, cx)
                }));
            }
            let other = self.other_pane_label(side);
            items.push(self.menu_item(cx, format!("Copy to {other}{suffix}"), Some(IconName::FileCopyOutlined), Some("C"), true, move |this, window, cx| {
                this.ask_transfer(side, false, window, cx)
            }));
            items.push(self.menu_item(cx, format!("Move to {other}{suffix}"), Some(IconName::DriveFileMoveOutlined), Some("M"), true, move |this, window, cx| {
                this.ask_transfer(side, true, window, cx)
            }));
            let label = if marked { "Unmark" } else { "Mark" };
            items.push(self.menu_item(cx, label, Some(IconName::Check), Some("Space"), true, move |this, _, cx| {
                this.tab_mut().pane_mut(side).state.toggle_select(index);
                cx.notify();
            }));
            let compare_group = !targets.is_empty() && targets.iter().all(|e| !e.is_dir) && targets.len() <= 2;
            items.push(MenuItem::Divider);
            items.push(self.menu_item(cx, format!("Compress...{suffix}"), Some(IconName::ArchiveOutlined), Some("Z"), true, move |this, window, cx| {
                this.ask_compress(side, window, cx)
            }));
            let local = self.tab().pane(side).target.is_local();
            if let [one] = targets.as_slice()
                && !one.is_dir
                && nexus_core::files::archive::archive_kind_of(crate::explorer::ops::leaf(&one.path, local)).is_some()
            {
                items.push(self.menu_item(cx, "Extract Here", Some(IconName::ArchiveOutlined), Some("X"), true, move |this, window, cx| {
                    this.ask_extract(side, window, cx)
                }));
            }
            if compare_group {
                let mark = self.compare_mark.clone();
                let current = (targets.len() == 1).then(|| self.compare_file_of(side, &targets[0]));
                let with_mark = match (&mark, &current) {
                    (Some(m), Some(c)) if !m.same_as(c) => Some(m.name.clone()),
                    _ => None,
                };
                items.push(MenuItem::Divider);
                if targets.len() == 2 {
                    items.push(self.menu_item(cx, "Compare Selected", Some(IconName::CompareArrows), Some("="), true, move |this, window, cx| {
                        this.initiate_compare(side, window, cx)
                    }));
                }
                if let Some(name) = &with_mark {
                    items.push(self.menu_item(cx, format!("Compare with '{name}'"), Some(IconName::CompareArrows), Some("="), true, move |this, window, cx| {
                        this.initiate_compare(side, window, cx)
                    }));
                }
                if targets.len() == 1 {
                    let key = with_mark.is_none().then_some("=");
                    items.push(self.menu_item(cx, "Select for Compare", Some(IconName::CompareArrows), key, true, move |this, _, cx| {
                        this.select_for_compare(side, cx)
                    }));
                }
            }
        }
        items.push(MenuItem::Divider);
        items.extend(self.new_items(side, cx));
        items.push(self.menu_item(cx, "Refresh", Some(IconName::Refresh), None, true, move |this, _, cx| this.refresh(side, cx)));
        // Windows knows nothing of a node's files.
        if cfg!(windows) && !entry.is_parent() && self.tab().pane(side).target.is_local() {
            items.push(MenuItem::Divider);
            let targets = self.targets(side);
            let space = self.launcher.cloud_space(&targets);
            if space != CloudSpace::NotCloud {
                let label = if targets.len() > 1 { format!("Free up space ({} items)", targets.len()) } else { "Free up space".to_string() };
                items.push(self.menu_item(cx, label, Some(IconName::CloudOutlined), None, space == CloudSpace::OnDisk, move |this, _, cx| {
                    this.free_up_space(side, cx)
                }));
            }
            items.extend([
                self.menu_item(cx, "Show in Windows File Explorer", Some(IconName::FolderOpen), None, true, move |this, _, cx| {
                    this.show_in_explorer(side, cx)
                }),
                self.menu_item(cx, "Properties", Some(IconName::InfoOutline), Some("Alt+Enter"), true, move |this, _, cx| {
                    this.show_properties(side, cx)
                }),
            ]);
        }
        Some(items)
    }

    /// The right button below the rows.
    pub(super) fn blank_menu(&mut self, side: Side, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.blank_down(side, window, cx);
        let any = self.tab().pane(side).state.has_selectable();
        let dual = self.tab().dual;
        let dir = self.tab().pane(side).path.clone();
        let mut items = Vec::from(self.new_items(side, cx));
        let here = FileEntry { name: dir.clone(), path: dir.clone(), is_dir: true, size: 0, modified: None, modified_text: None };
        items.push(self.menu_item(cx, "Copy Path", Some(IconName::CopyOutlined), None, true, move |this, _, cx| {
            this.copy_paths(vec![dir.clone()], cx)
        }));
        items.extend(self.editor_items(cx, side, vec![here]));
        items.extend([
            MenuItem::Divider,
            self.menu_item(cx, "Refresh", Some(IconName::Refresh), None, true, move |this, _, cx| this.refresh(side, cx)),
            self.menu_item(cx, "Select All", None, Some("Ctrl+A"), any, move |this, _, cx| {
                this.tab_mut().pane_mut(side).state.toggle_select_all();
                cx.notify();
            }),
            self.menu_item(cx, "Filter", Some(IconName::Search), Some("/"), any, move |this, window, cx| {
                this.open_filter(side, window, cx)
            }),
            MenuItem::Divider,
            self.menu_item(cx, "Go to Path...", Some(IconName::EditOutlined), None, true, move |this, window, cx| {
                this.ask_path(side, window, cx)
            }),
            self.menu_item(cx, "Parent Folder", Some(IconName::ArrowUpward), Some("Backspace"), true, move |this, _, cx| {
                this.go_parent(side, cx)
            }),
            MenuItem::Divider,
            self.menu_item(cx, "Switch Node...", Some(IconName::StorageRounded), Some("F2"), true, move |this, window, cx| {
                this.pick_for_pane(side, window, cx)
            }),
            self.menu_item(
                cx,
                if dual { "Single Pane" } else { "Dual Pane" },
                Some(if dual { IconName::ViewAgenda } else { IconName::ViewColumn }),
                Some("Ctrl+D"),
                true,
                |this, _, cx| this.toggle_dual(cx),
            ),
        ]);
        show_popup_menu(window, cx, at, items);
    }

    /// `New File`, `New Folder` and `Paste from Clipboard`, in both menus.
    fn new_items(&self, side: Side, cx: &mut Context<Self>) -> [MenuItem; 3] {
        [
            self.menu_item(cx, "New File", Some(IconName::InsertDriveFileOutlined), Some("N"), true, move |this, window, cx| {
                this.ask_new(side, false, window, cx)
            }),
            self.menu_item(cx, "New Folder", Some(IconName::CreateNewFolderOutlined), Some("Shift+N"), true, move |this, window, cx| {
                this.ask_new(side, true, window, cx)
            }),
            self.menu_item(cx, "Paste from Clipboard", Some(IconName::ContentPasteGo), Some("Ctrl+V"), true, move |this, _, cx| {
                this.paste_from_clipboard(side, cx)
            }),
        ]
    }

    // ---- dialogs ----

    /// The node picker for a new tab: the choice becomes the right pane.
    pub fn pick_for_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            NodePicker::open(window, cx, workspace, NodeTarget::Local, "", move |target, start, window, cx| {
                let _ = this.update(cx, |this, cx| this.add_tab_at(target, start, window, cx));
            });
        });
    }

    /// The node picker for a pane of the tab in front.
    pub fn pick_for_pane(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(side, cx);
        let workspace = self.workspace.clone();
        let tab = self.tab().id;
        let pane = self.tab().pane(side);
        let (current, dir) = (pane.target.clone(), pane.path.clone());
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            NodePicker::open(window, cx, workspace, current, &dir, move |target, start, window, cx| {
                let _ = this.update(cx, |this, cx| this.switch_node_at(tab, side, target, start, window, cx));
            });
        });
    }

    pub(super) fn ask_path(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(side, cx);
        let tab = self.tab().id;
        let pane = self.tab().pane(side);
        let (path, local) = (pane.path.clone(), pane.target.is_local());
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            PromptDialog::open_path(window, cx, path, local, move |path, _, cx| {
                let _ = this.update(cx, |this, cx| this.path_typed(tab, side, path, cx));
            });
        });
    }

    pub(super) fn ask_credentials(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.tab().id;
        let target = self.tab().pane(side).target.clone();
        let Some(endpoint) = target.endpoint() else { return };
        let username = endpoint.username.clone();
        let password = stored_password(&target);
        let title = format!("Credentials for {}", target.label());
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            CredentialsDialog::open(window, cx, title, "Connect", username, password, move |username, password, _, cx| {
                let _ = this.update(cx, |this, cx| this.use_credentials(tab, side, &username, &password, cx));
            });
        });
    }

    pub(super) fn show_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity();
        window.defer(cx, move |window, cx| AppearanceDialog::open(window, cx, page));
    }

    pub(super) fn show_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.defer(cx, HelpDialog::open);
    }

    // ---- keys ----

    /// A key the root did not take. True when the page did.
    pub fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        let ctrl = m.control || m.platform;
        let side = self.tab().active;

        // The terminal has the keyboard: only its tab keys are the page's
        // (`handleCliShortcut`); every other key is the terminal's.
        if self.cli_has_keyboard(window, cx) {
            if ctrl && !m.alt {
                match (key, m.shift) {
                    ("t" | "tab", shift) => {
                        if !e.is_held {
                            self.cli_step(if shift { -1 } else { 1 }, window, cx);
                        }
                        return true;
                    }
                    ("w", false) => {
                        if !e.is_held {
                            let active = self.tab().cli.active;
                            self.cli_close(active, window, cx);
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if self.filter_focused(window, cx) {
            // In the filter field: these four are the list's, the rest is
            // the field's.
            if ctrl || m.alt {
                return false;
            }
            match key {
                "escape" => {
                    if !e.is_held {
                        self.close_filter(side, window, cx);
                    }
                }
                "enter" => self.open_cursor(side, window, cx),
                "up" | "down" => {
                    self.tab_mut().pane_mut(side).state.move_cursor(if key == "down" { 1 } else { -1 });
                    self.show_cursor(side);
                    cx.notify();
                }
                _ => return false,
            }
            return true;
        }
        if m.alt {
            if key == "enter" && !ctrl && !m.shift {
                if !e.is_held {
                    self.show_properties(side, cx);
                }
                return true;
            }
            return false;
        }
        if ctrl {
            match (key, m.shift) {
                ("t", false) => self.pick_for_new_tab(window, cx),
                ("w", false) => self.close_tab(self.active, window, cx),
                ("tab", shift) => self.step_tab(if shift { -1 } else { 1 }, cx),
                ("h", false) => self.activate(Side::Left, cx),
                ("l", false) => self.activate(Side::Right, cx),
                ("space", false) => self.pick_for_pane(side, window, cx),
                ("d", false) => self.toggle_dual(cx),
                ("=" | "+" | "add", _) => self.zoom(true, cx),
                ("-" | "subtract", _) => self.zoom(false, cx),
                ("s", true) => self.show_appearance(window, cx),
                ("j", false) => self.ask_merge(side, window, cx),
                ("c", false) => self.copy_to_clipboard(side, cx),
                ("x", false) => self.cut_to_clipboard(side, cx),
                ("v", false) => self.paste_from_clipboard(side, cx),
                ("a", false) => {
                    self.tab_mut().pane_mut(side).state.toggle_select_all();
                    cx.notify();
                }
                _ => return false,
            }
            return true;
        }
        if key == "escape" && self.tab().pane(side).state.filtering() {
            if !e.is_held {
                self.close_filter(side, window, cx);
            }
            return true;
        }
        let step = |this: &mut Self, delta: i64, cx: &mut Context<Self>| {
            let state = &mut this.tab_mut().pane_mut(side).state;
            if m.shift {
                state.move_cursor_extending(delta);
            } else {
                state.move_cursor(delta);
            }
            this.show_cursor(side);
            cx.notify();
        };
        let all = self.tab().pane(side).state.shown().len() as i64;
        match key {
            "tab" => {
                // The other side is a terminal: there is no second file list to go to.
                if !e.is_held && !self.tab().cli.shown {
                    self.activate(side.other(), cx);
                }
            }
            "delete" | "d" if !m.shift => {
                if !e.is_held {
                    self.ask_delete(side, window, cx);
                }
            }
            "r" if !m.shift => {
                if !e.is_held {
                    self.ask_rename(side, window, cx);
                }
            }
            "c" | "m" if !m.shift && !m.control && !m.alt => {
                if !e.is_held {
                    self.ask_transfer(side, key == "m", window, cx);
                }
            }
            "z" | "x" if !m.shift && !m.control && !m.alt => {
                if !e.is_held {
                    if key == "z" {
                        self.ask_compress(side, window, cx);
                    } else {
                        self.ask_extract(side, window, cx);
                    }
                }
            }
            "n" => {
                if !e.is_held {
                    self.ask_new(side, m.shift, window, cx);
                }
            }
            "f2" => self.pick_for_pane(side, window, cx),
            // F1 is the app's (the Keyboard Shortcuts dialog); the root takes it first.
            "?" => self.show_help(window, cx),
            "/" if m.shift => self.show_help(window, cx),
            "/" => self.open_filter(side, window, cx),
            "space" => {
                if !e.is_held {
                    let state = &mut self.tab_mut().pane_mut(side).state;
                    if let Some(cursor) = state.cursor() {
                        state.toggle_select(cursor);
                        cx.notify();
                    }
                }
            }
            "up" | "k" => step(self, -1, cx),
            "down" | "j" => step(self, 1, cx),
            "pageup" => step(self, -10, cx),
            "pagedown" => step(self, 10, cx),
            "home" => step(self, -all, cx),
            "end" => step(self, all, cx),
            "=" => {
                if !e.is_held {
                    self.initiate_compare(side, window, cx)
                }
            }
            "enter" | "right" | "l" | "o" | "v" => {
                if !e.is_held {
                    self.open_cursor(side, window, cx)
                }
            }
            "backspace" | "left" | "h" => self.go_parent(side, cx),
            "escape" | "q" => {
                let state = &mut self.tab_mut().pane_mut(side).state;
                if state.has_cursor_or_selection() {
                    state.clear_selection();
                    cx.notify();
                } else if key == "q" {
                    if self.tabs.len() > 1 {
                        self.close_tab(self.active, window, cx);
                    } else {
                        with_root(window, cx, |root, _, cx| root.select_page(Page::Nexus, cx));
                    }
                }
            }
            _ => return false,
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn status_text(&self) -> Option<String> {
        self.status.as_ref().map(|(text, _)| text.to_string())
    }

    #[cfg(test)]
    pub(crate) fn set_launcher(&mut self, launcher: Arc<dyn Launcher>) {
        self.launcher = launcher;
        self.editors.clear();
    }

    #[cfg(test)]
    pub(crate) fn names(&self, side: Side) -> Vec<String> {
        self.tab().pane(side).state.shown().iter().map(|e| e.name.clone()).collect()
    }
}

/// The node a pane shows while it loads and in the idle status bar.
pub(super) fn loading_text(pane: &Pane) -> String {
    format!("Connecting to {}...", long_label(&pane.target))
}
