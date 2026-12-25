//! The Nexus page: the tab strip over one or two panes of session tabs
//! (`nexus_screen.dart`, `nexus_screen_view.dart`, `nexus_screen_tabs.dart`,
//! `nexus_screen_tab_strip.dart`, commit b9040a3).
//!
//! Every tab owns a workspace session: closing a tab closes its session.
//! A tab's body is its `TerminalView`.

use std::collections::HashMap;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, CursorStyle, Div, Entity, EventEmitter, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Task,
    Window, WeakEntity, canvas, div, prelude::FluentBuilder, px, svg,
};
use nexus_core::agents::AgentState;
use nexus_core::broadcast::{BroadcastTarget, History, Selection};
use nexus_core::settings::{SettingsStore, TabStyle};
use nexus_core::workspace::{SessionId, Workspace, WorkspaceEvent};

use crate::agents::look::{self, AGE_TICK, SPIN_STEPS, SPIN_TICK, agent_icon, agent_look, agent_status, agent_tooltip};
use crate::agents::model::AgentRow;
use crate::nexus::command_pane::{CommandPane, PANE_ROOM, Sending};
use crate::nexus::fullscreen::Fullscreen;
use crate::nexus::runbook_run::Run;
use crate::assets::IconName;
use crate::groups::model::{SidebarPick, TabFilter, TabRow, hidden_tabs};
use crate::groups::sidebar::add_to_group_entry;
use crate::nexus::status_bar::{bar_state, broadcast_control, render_status_bar};
use crate::nexus::tab_strip::{
    DOT_GAP, DOT_SIZE, NEW_TAB_WIDTH, STRIP_HEIGHT, list_pad_left, status_dot_color, tab_metrics, tab_width,
};
use crate::nexus::tabs::{Pane, Tab, Tabs, duplicate_insert_index};
use crate::palette::items::{PaletteEntry, palette_entries};
use crate::palette::view::CommandPalette;
use crate::runbook::{RunbookEvent, RunbookSidebar};
use crate::shell::title_bar::dart_tooltip;
use crate::shell::toast::ToastKind;
use crate::terminal::view::{TerminalEvent, TerminalView, log_failed_text};
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::app_dialog::{ConfirmSpec, app_confirm};
use crate::widgets::menu::{MenuItem, show_popup_menu};
use crate::widgets::tab_strip::{TabSlot, close_all_button, tab_frame, tab_slot};

/// The grid a session opens with; its terminal view resizes it to fit.
const OPEN_GRID: (u16, u16) = (80, 24);

/// Between an agent's icon, the tab's text and the mark of its state.
const AGENT_GAP: f32 = 6.0;
/// The line with the agent's name above its terminal.
const AGENT_HEAD_HEIGHT: f32 = 28.0;

/// What the page asks the root to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NexusEvent {
    Toast(SharedString, ToastKind, Duration),
}

pub struct NexusView {
    workspace: Workspace,
    tabs: Tabs,
    /// Key focus of the page when no terminal can take it.
    focus: FocusHandle,
    /// Each tab's terminal, made when the page first renders the tab.
    terminals: HashMap<SessionId, Entity<TerminalView>>,
    /// Focus the active terminal once it exists (`autofocus: true`).
    focus_pending: bool,
    /// The tab under the pointer (pill shows its close button).
    hovered: Option<SessionId>,
    /// Width of each pane's tab strip at the last paint (left, right); the
    /// tabs share it out (`tab_width`).
    strip_widths: [Rc<Cell<f32>>; 2],
    /// Width of the status bar at the last paint: narrow bars drop items.
    bar_width: Rc<Cell<f32>>,
    /// The runbook sidebar, made when it is first shown and kept after (Dart's
    /// `keepAlive`), so its open documents stay.
    runbook: Option<Entity<RunbookSidebar>>,
    runbook_visible: bool,
    /// The session that fills the screen.
    pub(crate) fullscreen: Option<Fullscreen>,
    /// `right_sidebar_width`, as the page shows it (Settings is saved after).
    runbook_width: f32,
    /// Pointer x and sidebar width when a drag of its handle started.
    runbook_drag: Option<(f32, f32)>,
    _runbook_events: Option<Subscription>,
    /// The Command Pane, made when it is first shown.
    pub(crate) command_pane: Option<CommandPane>,
    /// The tabs a command goes to; kept while the pane is hidden.
    pub(crate) selection: Selection,
    pub(crate) history: History,
    pub(crate) sending: Option<Sending>,
    /// The script being sent.
    pub(crate) runbook_run: Option<Run>,
    /// Which tabs the strip shows: the sidebar's choice (groups design §5.1).
    filter: TabFilter,
    /// Whether the choice is that filter's row or has moved on to a session.
    pick: SidebarPick,
    /// How far the rings of the working agents have turned; one clock turns
    /// them all, and it runs only while an agent works.
    spin_step: u8,
    spin: Option<Task<()>>,
    /// The clock of the times in the Agents panel; it runs while a tab has an
    /// agent.
    ages: Option<Task<()>>,
    _events: Task<()>,
}

/// The sidebar's width goes from 320 to 1200, and 440 is the default.
const RUNBOOK_MIN_WIDTH: f32 = 320.0;
const RUNBOOK_MAX_WIDTH: f32 = 1200.0;
const RUNBOOK_DEFAULT_WIDTH: f32 = 440.0;
/// The step of the Alt+Shift keys.
const RUNBOOK_STEP: f32 = 40.0;
/// `SidebarResizeHandle.width`.
const RUNBOOK_HANDLE: f32 = 5.0;
/// The terminals keep at least this much of the page.
const RUNBOOK_KEEP_MAIN: f32 = 400.0;

impl EventEmitter<NexusEvent> for NexusView {}

impl NexusView {
    pub fn new(workspace: Workspace, cx: &mut Context<Self>) -> Self {
        let mut events = workspace.subscribe();
        let task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let alive = this.update(cx, |view, cx| view.on_workspace_event(event, cx));
                if alive.is_err() {
                    break;
                }
            }
        });
        NexusView {
            workspace,
            tabs: Tabs::default(),
            focus: cx.focus_handle(),
            terminals: HashMap::new(),
            focus_pending: false,
            hovered: None,
            strip_widths: Default::default(),
            bar_width: Default::default(),
            runbook: None,
            runbook_visible: false,
            fullscreen: None,
            runbook_width: RUNBOOK_DEFAULT_WIDTH,
            runbook_drag: None,
            _runbook_events: None,
            command_pane: None,
            selection: Selection::default(),
            history: History::default(),
            sending: None,
            runbook_run: None,
            filter: TabFilter::All,
            pick: SidebarPick::default(),
            spin_step: 0,
            spin: None,
            ages: None,
            _events: task,
        }
    }

    // ---- the agents in the tabs ----

    /// Of [`SPIN_STEPS`]: how far a working agent's ring has turned.
    pub fn spin_step(&self) -> u8 {
        self.spin_step
    }

    /// What the strip writes on the tab. `Tab::title` stays the session's
    /// name: everything that picks a session by name goes by that.
    pub(crate) fn tab_text(&self, tab: &Tab) -> String {
        let auto_width = {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            settings.get().nexus_tab_width <= 0
        };
        look::tab_text(&tab.title, self.workspace.agent(tab.session).as_ref(), auto_width)
    }

    /// The tabs with an agent, in the order of `strip_tabs`; those the filter
    /// hides are among them.
    pub fn agent_rows(&self) -> Vec<AgentRow> {
        let row = |t: TabRow| {
            let (info, since) = (self.workspace.agent(t.session)?, self.workspace.agent_since(t.session)?);
            Some(AgentRow { session: t.session, session_name: t.title, info, since })
        };
        self.strip_tabs().into_iter().filter_map(row).collect()
    }

    /// Goes to a tab from outside the strip. One the filter hides brings
    /// every tab back; the broadcast target stays (only a choice of the person
    /// moves it).
    pub fn show_tab(&mut self, session: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_hidden(session) {
            self.filter = TabFilter::All;
            self.refresh_filter();
        }
        self.activate(session, window, cx);
    }

    fn has_agent(&self) -> bool {
        self.any_agent(|_| true)
    }

    fn an_agent_works(&self) -> bool {
        self.any_agent(|state| state == AgentState::Working)
    }

    fn any_agent(&self, which: fn(AgentState) -> bool) -> bool {
        let mut tabs = self.tabs.left().iter().chain(self.tabs.right());
        tabs.any(|t| self.workspace.agent(t.session).is_some_and(|a| which(a.state)))
    }

    /// Starts the clock of the rings, unless it runs or nothing would turn.
    /// It stops by itself, with the rings upright again.
    fn turn_icons(&mut self, cx: &mut Context<Self>) {
        if self.spin.is_some() || !self.an_agent_works() {
            return;
        }
        self.spin = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SPIN_TICK).await;
                let turns = this.update(cx, |view, cx| {
                    let turns = view.an_agent_works();
                    view.spin_step = if turns { (view.spin_step + 1) % SPIN_STEPS } else { 0 };
                    if !turns {
                        view.spin = None;
                    }
                    cx.notify();
                    turns
                });
                if !matches!(turns, Ok(true)) {
                    return;
                }
            }
        }));
    }

    /// Starts the clock of the times, unless it runs or there is no agent. It
    /// stops by itself after the last one.
    fn move_ages_on(&mut self, cx: &mut Context<Self>) {
        if self.ages.is_some() || !self.has_agent() {
            return;
        }
        self.ages = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AGE_TICK).await;
                let goes_on = this.update(cx, |view, cx| {
                    let goes_on = view.has_agent();
                    if goes_on {
                        cx.notify();
                    } else {
                        view.ages = None;
                    }
                    goes_on
                });
                if !matches!(goes_on, Ok(true)) {
                    return;
                }
            }
        }));
    }

    // ---- the runbook sidebar ----

    pub(crate) fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub fn runbook(&self) -> Option<&Entity<RunbookSidebar>> {
        self.runbook.as_ref()
    }

    #[cfg(test)]
    pub fn runbook_width(&self) -> f32 {
        self.runbook_width
    }

    pub fn is_session_fullscreen(&self) -> bool {
        self.fullscreen.is_some()
    }

    /// `toggleSessionFullscreen`: of `session`, or of the active one.
    pub fn toggle_session_fullscreen(&mut self, session: Option<SessionId>, window: &mut Window, cx: &mut Context<Self>) {
        if self.fullscreen.is_some() {
            self.exit_fullscreen(window, cx);
            return;
        }
        let Some(session) = session.or_else(|| self.shown(self.tabs.effective_pane())) else { return };
        let Some((pane, index)) = self.tabs.position(session) else { return };
        self.tabs.select(pane, index);
        let was_window = window.is_fullscreen();
        if !was_window {
            window.toggle_fullscreen();
        }
        self.fullscreen = Some(Fullscreen::new(session, was_window, cx));
        self.focus_active(window, cx);
        cx.notify();
    }

    pub fn exit_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.fullscreen.take() else { return };
        if !f.was_window && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Ends the session fullscreen and leaves the window as it is.
    pub(crate) fn forget_fullscreen(&mut self, cx: &mut Context<Self>) {
        if self.fullscreen.take().is_some() {
            cx.notify();
        }
    }

    /// Fullscreen shows one session: it ends when that one is no longer the
    /// active one (closed, another opened or picked), or when the window was
    /// taken out of fullscreen.
    pub(crate) fn follow_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.shown(self.tabs.effective_pane());
        let windowed = !window.is_fullscreen();
        let Some(f) = self.fullscreen.as_mut() else { return };
        f.confirmed |= !windowed;
        if active != Some(f.session) || (f.confirmed && windowed) {
            self.exit_fullscreen(window, cx);
        }
    }

    /// `isRightSidebarVisible`.
    pub fn runbook_visible(&self) -> bool {
        self.runbook_visible
    }

    /// The keyboard is in the sidebar (`_sidebarKey.currentState?.isFocused`).
    pub fn runbook_focused(&self, window: &Window, cx: &App) -> bool {
        self.runbook_visible && self.runbook.as_ref().is_some_and(|r| r.read(cx).is_focused(window, cx))
    }

    /// The sidebar entity, made on first use.
    fn runbook_entity(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<RunbookSidebar> {
        if let Some(existing) = &self.runbook {
            return existing.clone();
        }
        let workspace = self.workspace.clone();
        let entity = cx.new(|cx| RunbookSidebar::new(workspace, cx));
        self._runbook_events = Some(cx.subscribe_in(&entity, window, |this, sidebar, event: &RunbookEvent, window, cx| match event {
            RunbookEvent::Run(request) => this.run_script(sidebar.clone(), request.clone(), window, cx),
            RunbookEvent::Stop => this.stop_run(cx),
            RunbookEvent::PickTarget(request) => this.pick_target(sidebar.clone(), request.clone(), window, cx),
            RunbookEvent::Toast(text, kind, duration) => cx.emit(NexusEvent::Toast(text.clone(), *kind, *duration)),
            RunbookEvent::Close => {
                // The close button goes back to the terminal.
                this.runbook_visible = false;
                this.focus_pending = true;
                cx.notify();
            }
        }));
        self.runbook_width = {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            (settings.get().right_sidebar_width as f32).clamp(RUNBOOK_MIN_WIDTH, RUNBOOK_MAX_WIDTH)
        };
        self.runbook = Some(entity.clone());
        entity
    }

    /// `toggleRightSidebar`: shown, it takes the keyboard; hidden, the terminal does.
    pub fn toggle_runbook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.runbook_visible {
            self.runbook_visible = false;
            self.focus_active(window, cx);
        } else {
            let sidebar = self.runbook_entity(window, cx);
            self.runbook_visible = true;
            sidebar.update(cx, |s, cx| s.focus_sidebar(window, cx));
        }
        cx.notify();
    }

    /// Alt+L: shown if it was hidden, and focused.
    pub fn focus_runbook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sidebar = self.runbook_entity(window, cx);
        self.runbook_visible = true;
        sidebar.update(cx, |s, cx| s.focus_sidebar(window, cx));
        cx.notify();
    }

    /// `setRightSidebarWidth(persist: true)`.
    fn set_runbook_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let width = width.clamp(RUNBOOK_MIN_WIDTH, RUNBOOK_MAX_WIDTH);
        self.runbook_width = width;
        let store = self.workspace.settings();
        cx.background_executor()
            .spawn(async move {
                let _ = SettingsStore::update_blocking(&store, move |s| s.right_sidebar_width = width as f64);
            })
            .detach();
        cx.notify();
    }

    /// Alt+Shift+Left/H widen the sidebar, Alt+Shift+Right/L narrow it.
    pub fn step_runbook_width(&mut self, wider: bool, window: &Window, cx: &mut Context<Self>) {
        if self.runbook_visible {
            let shown = self.runbook_shown_width(window);
            let next = if wider { shown + RUNBOOK_STEP } else { shown - RUNBOOK_STEP };
            self.set_runbook_width(next, cx);
        }
    }

    /// Alt+= .
    pub fn reset_runbook_width(&mut self, cx: &mut Context<Self>) {
        if self.runbook_visible {
            self.set_runbook_width(RUNBOOK_DEFAULT_WIDTH, cx);
        }
    }

    /// `_rightSidebarWidth`: the saved width, but the terminals keep 400 px
    /// beside the left sidebar.
    fn runbook_shown_width(&self, window: &Window) -> f32 {
        let left = {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            settings.get().left_sidebar_width as f32
        };
        let room = f32::from(window.viewport_size().width) - left - RUNBOOK_KEEP_MAIN;
        self.runbook_width.clamp(0.0, room.max(240.0))
    }

    fn runbook_handle(&self, p: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let dragging = self.runbook_drag.is_some();
        div()
            .id("runbook_sidebar_drag_handle")
            .debug_selector(|| "runbook_sidebar_drag_handle".to_string())
            .flex_shrink_0()
            .w(px(RUNBOOK_HANDLE))
            .h_full()
            .cursor(CursorStyle::ResizeLeftRight)
            .hover(|s| s.bg(p.primary.with_alpha(0.35).hsla()))
            .when(dragging, |d| d.bg(p.primary.with_alpha(0.5).hsla()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if e.click_count >= 2 {
                        this.runbook_drag = None;
                        this.set_runbook_width(RUNBOOK_DEFAULT_WIDTH, cx);
                    } else {
                        let width = this.runbook_shown_width(window);
                        this.runbook_drag = Some((f32::from(e.position.x), width));
                        cx.notify();
                    }
                }),
            )
            .into_any_element()
    }

    fn runbook_drag_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((start_x, start_width)) = self.runbook_drag else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.runbook_drag_end(cx);
            return;
        }
        // The sidebar is on the right: dragging left makes it wider.
        let width = (start_width + start_x - f32::from(e.position.x)).clamp(RUNBOOK_MIN_WIDTH, RUNBOOK_MAX_WIDTH);
        if width != self.runbook_width {
            self.runbook_width = width;
            cx.notify();
        }
    }

    fn runbook_drag_end(&mut self, cx: &mut Context<Self>) {
        if let Some((_, start)) = self.runbook_drag.take() {
            // A click that moved nothing saves nothing.
            if self.runbook_width != start {
                self.set_runbook_width(self.runbook_width, cx);
            }
            cx.notify();
        }
    }

    
    pub fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    /// Whether this page has the terminal of `session` on it now: in one of
    /// the halves, or alone in fullscreen.
    pub(crate) fn has_in_view(&self, session: SessionId) -> bool {
        if let Some(full) = &self.fullscreen {
            return full.session == session;
        }
        [Pane::Left, Pane::Right].into_iter().any(|pane| self.tabs.shown_tab(pane).is_some_and(|t| t.session == session))
    }

    /// The session in front (Ctrl+W, a Runbook's `Active Tab`): never one
    /// the filter hides.
    pub(crate) fn front_session(&self) -> Option<SessionId> {
        self.tabs.front_tab().map(|t| t.session)
    }

    pub fn filter(&self) -> &TabFilter {
        &self.filter
    }

    pub fn sidebar_pick(&self) -> &SidebarPick {
        &self.pick
    }

    /// Moves the sidebar's highlight alone: no tab is shown or hidden.
    pub fn set_sidebar_pick(&mut self, pick: SidebarPick, cx: &mut Context<Self>) {
        self.pick = pick;
        cx.notify();
    }

    /// The sidebar's choice: which tabs the strip shows, and the broadcast
    /// target with it (`Terminal` is all tabs, a group its tabs, `Lainnya`
    /// the tabs in no group as they are now).
    pub fn set_filter(&mut self, filter: TabFilter, cx: &mut Context<Self>) {
        match &filter {
            TabFilter::All => self.selection.select_all(),
            TabFilter::Group(id) => self.selection.pick_group(id),
            TabFilter::Others => {
                let groups = self.workspace.groups();
                let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
                let strip = self.strip_tabs();
                let hidden = hidden_tabs(&TabFilter::Others, &groups.groups(), &strip);
                self.selection.pick_only(strip.iter().map(|t| t.session).filter(|s| !hidden.contains(s)).collect());
            }
        }
        self.filter = filter;
        self.pick = SidebarPick::Filter;
        self.refresh_filter();
        self.focus_pending = true;
        cx.notify();
    }

    /// Hides the tabs the choice leaves out. A group that is gone (or groups
    /// that cannot be read) is `Terminal` again, the target untouched; ticked
    /// groups that are gone leave the broadcast target. A picked member that
    /// is no longer listed gives the highlight back to the choice's row.
    fn refresh_filter(&mut self) {
        if let SidebarPick::Member { group, profile } = &self.pick
            && !self.lists_member(group, profile)
        {
            self.pick = SidebarPick::Filter;
        }
        let groups = self.workspace.groups();
        let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
        let readable = groups.is_on() && groups.broken().is_none();
        let strip = self.strip_tabs();
        let gone = match &self.filter {
            TabFilter::All => false,
            TabFilter::Group(id) => !readable || groups.get(id).is_none(),
            // `Lainnya` left the sidebar: no tab is in no group any more.
            TabFilter::Others => {
                !readable || hidden_tabs(&TabFilter::Others, &groups.groups(), &strip).len() == strip.len()
            }
        };
        if gone {
            self.filter = TabFilter::All;
        }
        if readable {
            self.selection.retain_groups(|id| groups.get(id).is_some());
        }
        let hidden = hidden_tabs(&self.filter, &groups.groups(), &strip);
        drop(groups);
        self.tabs.set_hidden(hidden);
    }

    /// Whether `group` holds the session `profile` and this PC knows it.
    fn lists_member(&self, group: &str, profile: &str) -> bool {
        let known = {
            let sessions = self.workspace.sessions();
            let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.session(profile).is_some()
        };
        let groups = self.workspace.groups();
        let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
        known && groups.get(group).is_some_and(|g| g.sessions.iter().any(|s| s == profile))
    }

    /// Every open tab as the strip shows it: the left pane, then the right.
    pub fn strip_tabs(&self) -> Vec<TabRow> {
        let tabs = self.tabs.left().iter().chain(self.tabs.right());
        tabs.map(|t| TabRow { session: t.session, profile_id: t.profile_id.clone(), title: t.title.clone() }).collect()
    }

    fn on_workspace_event(&mut self, event: WorkspaceEvent, cx: &mut Context<Self>) {
        match event {
            WorkspaceEvent::StateChanged { id, .. } if self.tabs.position(id).is_some() => cx.notify(),
            WorkspaceEvent::AgentChanged { id } if self.tabs.position(id).is_some() => {
                self.turn_icons(cx);
                self.move_ages_on(cx);
                cx.notify();
            }
            // `_onLogFailure`: an error snack bar for 8 s.
            WorkspaceEvent::LogFailed { id, error, disk_full, .. } => {
                let label = self.workspace.open_sessions().into_iter().find(|s| s.id == id).map(|s| s.label);
                if let Some(label) = label {
                    let text = log_failed_text(&label, &error, disk_full);
                    cx.emit(NexusEvent::Toast(text.into(), ToastKind::Error, Duration::from_secs(8)));
                }
            }
            // Closed by the workspace (auto-close on disconnect): drop the tab;
            // its session is gone already.
            WorkspaceEvent::Closed { id } => {
                if let Some((pane, index)) = self.tabs.position(id) {
                    self.tabs.close(pane, index);
                    self.terminals.remove(&id);
                    self.command_tabs_closed(cx);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// `connectSessionProfile`: a new tab at the end of the left pane.
    pub fn open_profile(&mut self, profile_id: &str, cx: &mut Context<Self>) -> Option<SessionId> {
        self.open_profile_in(profile_id, Pane::Left, cx)
    }

    /// `connectSessionProfile(toRightPane:)`: a new tab at the end of `pane`.
    pub fn open_profile_in(&mut self, profile_id: &str, pane: Pane, cx: &mut Context<Self>) -> Option<SessionId> {
        let title = {
            let sessions = self.workspace.sessions();
            let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.session(profile_id).map(|s| s.name.clone())
        };
        let Some(title) = title else {
            self.toast(format!("Session not found: {profile_id}"), cx);
            return None;
        };
        let at = self.tabs.tabs(pane).len();
        self.open_tab(profile_id, title, pane, at, cx)
    }

    fn open_tab(&mut self, profile_id: &str, title: String, pane: Pane, at: usize, cx: &mut Context<Self>) -> Option<SessionId> {
        match self.workspace.open_session(profile_id, OPEN_GRID) {
            Ok(session) => {
                self.tabs.open_at(pane, at, Tab { session, profile_id: profile_id.to_string(), title });
                self.pick = SidebarPick::Tab;
                // A tab the choice would hide shows every tab again; the
                // broadcast target stays (only a choice of the person moves it).
                self.refresh_filter();
                if self.tabs.is_hidden(session) {
                    self.filter = TabFilter::All;
                    self.refresh_filter();
                    // The new tab is in front, as without a filter.
                    if let Some((pane, index)) = self.tabs.position(session) {
                        self.tabs.select(pane, index);
                    }
                }
                self.focus_pending = true;
                cx.notify();
                Some(session)
            }
            Err(e) => {
                self.toast(format!("Could not open {title}: {e}"), cx);
                None
            }
        }
    }

    fn toast(&self, text: String, cx: &mut Context<Self>) {
        cx.emit(NexusEvent::Toast(text.into(), ToastKind::Error, Duration::from_secs(4)));
    }

    /// `_duplicateTab`: same target, titled `<base> #N`, placed after the
    /// last lower-numbered duplicate in the same pane.
    pub fn duplicate(&mut self, session: SessionId, cx: &mut Context<Self>) -> Option<SessionId> {
        let (pane, index) = self.tabs.position(session)?;
        let source = self.tabs.tabs(pane)[index].clone();
        let title = self.tabs.duplicate_title(&source.title);
        let labels: Vec<&str> = self.tabs.tabs(pane).iter().map(|t| t.title.as_str()).collect();
        let at = duplicate_insert_index(&labels, &title, index + 1);
        self.open_tab(&source.profile_id, title, pane, at, cx)
    }

    /// `_closeTab`: the tab and its session.
    pub fn close_tab(&mut self, session: SessionId, cx: &mut Context<Self>) {
        if let Some((pane, index)) = self.tabs.position(session)
            && let Some(tab) = self.tabs.close(pane, index)
        {
            self.terminals.remove(&tab.session);
            self.workspace.close_session(tab.session);
            self.command_tabs_closed(cx);
            cx.notify();
        }
    }

    /// `_closeActiveTab` (Ctrl+W).
    /// Only the tab in front: a tab the filter hides is never closed by it.
    pub fn close_active(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.front_session() {
            self.close_tab(session, cx);
        }
    }

    /// `_closeOtherTabs`.
    pub fn close_others(&mut self, session: SessionId, cx: &mut Context<Self>) {
        if let Some((pane, index)) = self.tabs.position(session) {
            for tab in self.tabs.close_shown_others(pane, index) {
                self.terminals.remove(&tab.session);
                self.workspace.close_session(tab.session);
            }
            self.command_tabs_closed(cx);
            cx.notify();
        }
    }

    /// `_closeAllTabs`.
    pub fn close_all(&mut self, cx: &mut Context<Self>) {
        for tab in self.tabs.close_all() {
            self.terminals.remove(&tab.session);
            self.workspace.close_session(tab.session);
        }
        self.command_tabs_closed(cx);
        cx.notify();
    }

    /// `_confirmAndCloseAll`: the Close All button and the menu entry.
    pub fn confirm_close_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let total = self.tabs.left().len() + self.tabs.right().len();
        if total == 0 {
            return;
        }
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let spec = ConfirmSpec::new(
                "Close All Tabs",
                format!("Are you sure you want to close all {total} active SSH connections?"),
            )
            .confirm_label("Close All")
            .danger();
            app_confirm(window, cx, spec, move |close, _, cx| {
                if close {
                    let _ = this.update(cx, |view, cx| view.close_all(cx));
                }
            });
        });
    }

    /// `_toggleSplitView`: off merges the right tabs into the left pane.
    pub fn toggle_split(&mut self, cx: &mut Context<Self>) {
        let on = !self.tabs.is_split();
        self.tabs.set_split(on);
        // Without panes "left" and "right" mean nothing (Dart goes back to all).
        // A choice of one's own stays: it must not grow by itself.
        if !on && matches!(self.selection.target(), BroadcastTarget::Left | BroadcastTarget::Right) {
            self.selection.select_all();
        }
        cx.notify();
    }

    pub fn next_tab(&mut self, cx: &mut Context<Self>) {
        self.tabs.next();
        self.pick = SidebarPick::Tab;
        self.focus_pending = true;
        cx.notify();
    }

    pub fn prev_tab(&mut self, cx: &mut Context<Self>) {
        self.tabs.prev();
        self.pick = SidebarPick::Tab;
        self.focus_pending = true;
        cx.notify();
    }

    pub fn select_number(&mut self, n: usize, cx: &mut Context<Self>) {
        self.tabs.select_number(n);
        self.pick = SidebarPick::Tab;
        self.focus_pending = true;
        cx.notify();
    }

    /// The tab its pane shows, if any.
    fn shown(&self, pane: Pane) -> Option<SessionId> {
        self.tabs.shown_tab(pane).map(|t| t.session)
    }

    /// The terminal of the focused pane's shown tab.
    pub fn active_terminal(&self) -> Option<&Entity<TerminalView>> {
        let session = self.shown(self.tabs.effective_pane()).or_else(|| self.shown(Pane::Right))?;
        self.terminals.get(&session)
    }

    /// Connects a stopped or failed tab again, as its `Restart` button does.
    pub fn restart_session(&mut self, session: SessionId, cx: &mut Context<Self>) {
        if let Some(term) = self.terminals.get(&session).cloned() {
            term.update(cx, |t, cx| t.restart(cx));
        }
    }

    #[cfg(test)]
    pub fn terminal(&self, session: SessionId) -> Option<&Entity<TerminalView>> {
        self.terminals.get(&session)
    }

    /// Alt+H (`_focusActiveTerminal`): the active tab's terminal.
    pub fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_terminal() {
            Some(t) => {
                let handle = t.read(cx).focus_handle().clone();
                window.focus(&handle, cx);
            }
            None => {
                // Not rendered yet: focus it when it is.
                self.focus_pending = true;
                cx.notify();
            }
        }
    }

    /// Makes the shown tabs' terminals, marks only them foreground and
    /// hands focus to the active one when asked.
    fn sync_terminals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown: Vec<SessionId> = [Pane::Left, Pane::Right].into_iter().filter_map(|p| self.shown(p)).collect();
        for &session in &shown {
            if !self.terminals.contains_key(&session) && self.workspace.terminal(session).is_some() {
                let workspace = self.workspace.clone();
                let view = cx.new(|cx| TerminalView::new(workspace, session, window, cx));
                cx.subscribe_in(&view, window, move |this, _, event: &TerminalEvent, window, cx| match event {
                    TerminalEvent::ToggleFullscreen => this.toggle_session_fullscreen(Some(session), window, cx),
                    TerminalEvent::CloseTab => this.close_tab(session, cx),
                    TerminalEvent::LogChanged => cx.notify(),
                })
                .detach();
                self.terminals.insert(session, view);
            }
        }
        let full = self.fullscreen.as_ref().map(|f| f.session);
        for (session, view) in &self.terminals {
            let active = shown.contains(session);
            view.update(cx, |v, _| {
                v.set_active(active);
                v.set_fullscreen(full == Some(*session));
            });
        }
        if self.focus_pending
            && let Some(handle) = self.active_terminal().map(|t| t.read(cx).focus_handle().clone())
        {
            self.focus_pending = false;
            window.focus(&handle, cx);
        }
    }

    /// Makes `session` the active tab of its pane, which gets the keyboard
    /// (a tab press, the Terminal sidebar's group list).
    pub fn activate(&mut self, session: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((pane, index)) = self.tabs.position(session) {
            self.tabs.select(pane, index);
            self.pick = SidebarPick::Tab;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    /// Tab press: select, or on the second press of a double-click duplicate.
    fn tab_mouse_down(&mut self, session: SessionId, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.click_count >= 2 {
            self.duplicate(session, cx);
            self.focus_active(window, cx);
        } else {
            self.activate(session, window, cx);
        }
    }

    /// "+" (`_showNewSessionPalette`): the sessions-only palette; the chosen
    /// sessions open in this pane.
    fn new_session_palette(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        let entries = {
            let sessions = self.workspace.sessions();
            let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
            palette_entries(&sessions, true)
        };
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            CommandPalette::open(window, cx, entries, move |chosen, _, cx| {
                for entry in chosen {
                    if let PaletteEntry::Session { id, .. } = entry {
                        let _ = this.update(cx, |view, cx| view.open_profile_in(&id, pane, cx));
                    }
                }
            });
        });
    }

    /// `_showTabContextMenu` without the pulse entries (a later task).
    fn tab_menu(&mut self, session: SessionId, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((pane, _)) = self.tabs.position(session) else { return };
        self.tabs.focus_pane(pane);
        let this = cx.entity().downgrade();
        let run = |f: fn(&mut NexusView, SessionId, &mut Window, &mut Context<NexusView>)| {
            let this: WeakEntity<NexusView> = this.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |view, cx| f(view, session, window, cx));
            }) as Rc<dyn Fn(&mut Window, &mut App)>
        };
        let action = |label: &str, icon: IconName, enabled: bool, on_click| MenuItem::Action {
            label: SharedString::from(label.to_string()),
            icon: Some(icon.file_path()),
            shortcut: None,
            enabled,
            danger: false,
            on_click,
        };
        let full = self.fullscreen.as_ref().is_some_and(|f| f.session == session);
        let mut items = vec![
            action(
                if full { "Exit Fullscreen" } else { "Fullscreen" },
                if full { IconName::FullscreenExit } else { IconName::Fullscreen },
                true,
                run(|v, s, window, cx| v.toggle_session_fullscreen(Some(s), window, cx)),
            ),
            action("Duplicate Tab", IconName::ControlPointDuplicate, true, run(|v, s, _, cx| {
                v.duplicate(s, cx);
            })),
            action("Close Tab", IconName::Close, true, run(|v, s, _, cx| v.close_tab(s, cx))),
            action(
                "Close Other Tabs",
                IconName::TabUnselected,
                self.tabs.tabs(pane).len() > 1,
                run(|v, s, _, cx| v.close_others(s, cx)),
            ),
            MenuItem::Divider,
            action("Close All Tabs", IconName::ClearAll, true, run(|v, _, window, cx| v.confirm_close_all(window, cx))),
        ];
        let profile = self.tabs.tabs(pane).iter().find(|t| t.session == session).map(|t| t.profile_id.clone());
        if let Some(entry) = profile.and_then(|id| add_to_group_entry(&self.workspace, vec![id], e.position)) {
            // After `Close Other Tabs`, before the divider.
            items.insert(4, entry);
        }
        if let Some(path) = self.workspace.log_path(session) {
            let path = path.display().to_string();
            items.push(MenuItem::Divider);
            items.push(action(
                "Copy Session Log Path",
                IconName::DescriptionOutlined,
                true,
                Rc::new(move |_, cx: &mut App| copy_log_path(&path, &this, cx)),
            ));
        }
        let position = e.position;
        window.defer(cx, move |window, cx| show_popup_menu(window, cx, position, items));
    }

    fn tab_title(&self, session: SessionId) -> SharedString {
        let tab = self.tabs.position(session).and_then(|(pane, i)| self.tabs.tabs(pane).get(i));
        tab.map(|t| SharedString::from(t.title.clone())).unwrap_or_default()
    }

    fn tab_style(&self) -> TabStyle {
        let settings = self.workspace.settings();
        let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
        settings.get().nexus_tab_style
    }
}

/// The tab menu's Copy Session Log Path: the clipboard and a toast (the
/// tab's terminal may not be the one on screen).
fn copy_log_path(path: &str, this: &WeakEntity<NexusView>, cx: &mut App) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(path.to_string()));
    let text: SharedString = format!("Log path copied: {path}").into();
    let _ = this.update(cx, |_, cx| cx.emit(NexusEvent::Toast(text, ToastKind::Success, Duration::from_secs(4))));
}

// Rendering.
impl NexusView {
    #[allow(clippy::too_many_arguments)]
    fn render_tab(
        &self,
        tab: &Tab,
        selector: String,
        active: bool,
        width: Option<f32>,
        style: TabStyle,
        p: &AppPalette,
        body: Rgba8,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let session = tab.session;
        let look = tab_metrics(style, active, self.hovered == Some(session), p, body);
        let status = self.workspace.status(session);
        let close_selector = selector.replacen("nexus-tab", "nexus-tab-close", 1);
        let agent = self.workspace.agent(session);
        let lead = match &agent {
            Some(info) => div()
                .mr(px(AGENT_GAP))
                .flex_shrink_0()
                .child(agent_icon(format!("nexus-tab-agent-{}", session.0), &agent_look(info, p)))
                .into_any_element(),
            None => div()
                .size(px(DOT_SIZE))
                .mr(px(DOT_GAP))
                .flex_shrink_0()
                .rounded_full()
                .bg(status_dot_color(status.as_ref(), p).hsla())
                .into_any_element(),
        };
        let trail = agent.as_ref().map(|info| {
            let mark = agent_status("nexus-tab", session, info.state, self.spin_step(), p);
            div().ml(px(AGENT_GAP)).flex_shrink_0().child(mark).into_any_element()
        });
        let this = cx.entity().downgrade();
        let slot = tab_slot(TabSlot {
            ids: [("nexus-tab", session.0).into(), ("nexus-tab-box", session.0).into(), ("nexus-tab-close", session.0).into()],
            selectors: [selector, close_selector],
            look,
            style,
            width,
            lead,
            title: self.tab_text(tab).into(),
            trail,
            close_tooltip: None,
            on_close: Rc::new(move |_, cx| {
                let _ = this.update(cx, |this, cx| this.close_tab(session, cx));
            }),
        });
        slot.when_some(agent, |s, info| s.tooltip(dart_tooltip(agent_tooltip(&tab.title, &info))))
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            let next = if *hovered {
                Some(session)
            } else if this.hovered == Some(session) {
                None
            } else {
                this.hovered
            };
            if next != this.hovered {
                this.hovered = next;
                cx.notify();
            }
        }))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.tab_mouse_down(session, e, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.tab_menu(session, e, window, cx);
        }))
        .into_any_element()
    }

    fn new_tab_button(&self, pane: Pane, p: &AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = if pane == Pane::Right { "nexus-new-tab-right" } else { "nexus-new-tab" };
        div()
            .debug_selector(move || id.to_string())
            .id(id)
            .flex_shrink_0()
            .h(px(STRIP_HEIGHT))
            .w(px(NEW_TAB_WIDTH))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(p.text.with_alpha(0.06).hsla()))
            .tooltip(dart_tooltip("New SSH session"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.new_session_palette(pane, window, cx)))
            .child(svg().path(IconName::Add.path()).size(px(16.0)).text_color(p.text.with_alpha(0.8).hsla()))
    }

    /// `_buildTabListContent`: the scrolling tabs and, outside them, "+"; or
    /// the empty-pane label.
    fn tab_list(&self, pane: Pane, style: TabStyle, p: &AppPalette, body: Rgba8, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tabs = self.tabs.tabs(pane);
        let right = pane == Pane::Right;
        // The strip's width is known at paint; a change lays the tabs out again.
        let measured = self.strip_widths[usize::from(right)].clone();
        let strip_width = measured.get();
        let view = cx.entity_id();
        let sizer = canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                if width != measured.get() {
                    measured.set(width);
                    cx.defer(move |cx| cx.notify(view));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let selector = if right { "nexus-tab-list-right" } else { "nexus-tab-list" };
        let row = div()
            .debug_selector(move || selector.to_string())
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .flex()
            .flex_row()
            .items_stretch()
            .child(sizer);
        if tabs.is_empty() {
            let label = if pane == Pane::Right { "Split Pane (Empty)" } else { "Left Pane (Empty)" };
            return row
                .child(
                    div()
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .text_size(px(12.0))
                        .italic()
                        .text_color(p.dim_text(0.5).hsla())
                        .child(label),
                )
                .child(self.new_tab_button(pane, p, cx));
        }
        let active = self.tabs.active(pane);
        let pad = list_pad_left(style);
        let tab_width = {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            tab_width(settings.get().nexus_tab_width, strip_width, self.tabs.shown_indices(pane).len(), pad)
        };
        let prefix = if right { "nexus-tab-right" } else { "nexus-tab" };
        let items: Vec<AnyElement> = tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| !self.tabs.is_hidden(t.session))
            .map(|(i, t)| self.render_tab(t, format!("{prefix}-{i}"), active == Some(i), tab_width, style, p, body, cx))
            .collect();
        // The list takes what its tabs need and no more than the strip has
        // left; "+" sits after the last tab and never scrolls out of sight.
        row.child(
            div()
                .id(if right { "nexus-tab-scroll-right" } else { "nexus-tab-scroll" })
                .flex_initial()
                .min_w_0()
                .h_full()
                .flex()
                .flex_row()
                .items_stretch()
                .overflow_x_scroll()
                .pl(px(pad))
                .children(items),
        )
        .child(self.new_tab_button(pane, p, cx))
    }

    fn split_button(&self, style: TabStyle, p: &AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let split = self.tabs.is_split();
        div()
            .id("nexus-split-button")
            .flex_shrink_0()
            .h(px(STRIP_HEIGHT))
            .px(px(10.0))
            .flex()
            .items_center()
            .cursor_pointer()
            .when(style == TabStyle::Classic, |d| d.border_l_1().border_color(p.input_border.hsla()))
            .when(split, |d| d.bg(p.primary.with_alpha(0.15).hsla()))
            .tooltip(dart_tooltip(if split { "Close split view" } else { "Split view" }))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_split(cx)))
            .child(
                svg()
                    .path(IconName::SplitScreen.path())
                    .w(px(16.0))
                    .h(px(14.4))
                    .text_color(if split { p.primary } else { p.dim_text(0.7) }.hsla()),
            )
    }

    /// `_buildCommandPaneToggleButton`.
    fn command_pane_button(&self, style: TabStyle, p: &AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.command_pane_visible();
        div()
            .id("nexus-command-pane-button")
            .debug_selector(|| "nexus-command-pane-button".to_string())
            .flex_shrink_0()
            .h(px(STRIP_HEIGHT))
            .px(px(10.0))
            .flex()
            .items_center()
            .cursor_pointer()
            .when(style == TabStyle::Classic, |d| d.border_l_1().border_color(p.input_border.hsla()))
            .when(open, |d| d.bg(p.primary.with_alpha(0.15).hsla()))
            .tooltip(dart_tooltip(if open { "Hide command pane (Ctrl+Shift+Space)" } else { "Show command pane (Ctrl+Shift+Space)" }))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_command_pane(window, cx)))
            .child(svg().path(IconName::Terminal.path()).size(px(16.0)).text_color(if open { p.primary } else { p.dim_text(0.7) }.hsla()))
    }

    fn close_all_button(&self, style: TabStyle, p: &AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity().downgrade();
        close_all_button("nexus-close-all", style, STRIP_HEIGHT, "Close all tabs", p, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.confirm_close_all(window, cx));
        })
    }

    /// `StyledTabBarFrame` around the strip row.
    fn tab_bar(&self, style: TabStyle, p: &AppPalette, body: Rgba8, cx: &mut Context<Self>) -> AnyElement {
        let total = self.tabs.left().len() + self.tabs.right().len();
        let tools = |this: &Self, cx: &mut Context<Self>| {
            let mut v: Vec<AnyElement> = Vec::new();
            if total > 1 {
                v.push(this.command_pane_button(style, p, cx).into_any_element());
            }
            v.push(this.split_button(style, p, cx).into_any_element());
            if total > 1 {
                v.push(this.close_all_button(style, p, cx).into_any_element());
            }
            v
        };
        let row = if self.tabs.is_split() {
            div()
                .size_full()
                .flex()
                .flex_row()
                .child(div().flex_1().min_w_0().h_full().flex().child(self.tab_list(Pane::Left, style, p, body, cx)))
                .child(div().w(px(1.0)).h_full().bg(p.input_border.hsla()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_row()
                        .child(self.tab_list(Pane::Right, style, p, body, cx))
                        .children(tools(self, cx)),
                )
        } else {
            div().size_full().flex().flex_row().child(self.tab_list(Pane::Left, style, p, body, cx)).children(tools(self, cx))
        };
        tab_frame(style, STRIP_HEIGHT, p, row)
    }

    /// The line above a terminal in which an agent runs: which agent, the
    /// session's own name, which the tab does not show then, and the mark of
    /// its state. A terminal in fullscreen has none.
    fn agent_head(&self, pane: Pane, p: &AppPalette, cx: &Context<Self>) -> Option<AnyElement> {
        if self.fullscreen.is_some() {
            return None;
        }
        let session = self.shown(pane)?;
        let info = self.workspace.agent(session)?;
        let ground = cx.global::<Theme>().terminal_colors().background;
        Some(
            div()
                .debug_selector(move || format!("agent-head-{}", session.0))
                .flex_none()
                .h(px(AGENT_HEAD_HEIGHT))
                .px(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(AGENT_GAP))
                .bg(Rgba8::rgb(ground.0, ground.1, ground.2).hsla())
                .border_b_1()
                .border_color(p.input_border.with_alpha(0.6).hsla())
                .text_size(px(12.0))
                .child(agent_icon(format!("agent-head-icon-{}", session.0), &agent_look(&info, p)))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(p.primary_text().hsla()).child(info.kind.label()))
                .child(div().flex_1().min_w_0().truncate().text_color(p.dim_text(0.6).hsla()).child(self.tab_title(session)))
                .child(agent_status("agent-head", session, info.state, self.spin_step(), p))
                .into_any_element(),
        )
    }

    /// `_buildPaneStack`: the active tab's body.
    fn pane_body(&self, pane: Pane, p: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let tabs = self.tabs.tabs(pane);
        let hint = match &self.filter {
            TabFilter::Group(id) if pane == Pane::Left && self.tabs.shown_indices(pane).is_empty() => {
                let groups = self.workspace.groups();
                let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
                groups.get(id).map(|g| g.name.clone())
            }
            _ => None,
        };
        let body = if let Some(name) = hint {
            empty_pane_state(format!("No open tabs in {name}. Double-click the group to open its sessions."), p)
                .debug_selector(|| "nexus-empty-filter".to_string())
                .into_any_element()
        } else if tabs.is_empty() {
            let message = if pane == Pane::Right {
                "Split view active. Open an SSH client to display here."
            } else {
                "Primary pane empty"
            };
            empty_pane_state(message, p).into_any_element()
        } else {
            match self.shown(pane).and_then(|s| self.terminals.get(&s)) {
                Some(view) => view.clone().into_any_element(),
                None => div().size_full().into_any_element(),
            }
        };
        div()
            .id(if pane == Pane::Right { "nexus-pane-right" } else { "nexus-pane-left" })
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, _| this.tabs.focus_pane(pane)))
            .children(self.agent_head(pane, p, cx))
            .child(div().flex_1().min_h_0().w_full().child(body))
            .into_any_element()
    }
}

/// `_buildEmptyPaneState`.
fn empty_pane_state(message: impl Into<SharedString>, p: &AppPalette) -> Div {
    let message: SharedString = message.into();
    div()
        .size_full()
        .p(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .bg(p.background.hsla())
        .child(svg().path(IconName::SplitscreenOutlined.path()).size(px(40.0)).text_color(p.title.with_alpha(0.35).hsla()))
        .child(div().mt(px(12.0)).text_size(px(13.0)).text_color(p.dim_text(0.7).hsla()).child(message))
}

/// `_buildEmptyState`: no tabs at all.
fn empty_state(p: &AppPalette) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .bg(p.background.hsla())
        .child(svg().path(IconName::Terminal.path()).size(px(64.0)).text_color(p.title.with_alpha(0.5).hsla()))
        .child(
            div()
                .mt(px(24.0))
                .text_size(px(24.0))
                .font_weight(FontWeight::THIN)
                .text_color(p.title.hsla())
                .child("NEXUS SSH TERMINAL"),
        )
        .child(
            div().mt(px(12.0)).text_size(px(13.0)).text_color(p.text.hsla()).child("Press Ctrl+Space to quick-connect to a node"),
        )
}

impl Render for NexusView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_filter();
        self.follow_fullscreen(window, cx);
        self.sync_terminals(window, cx);
        let theme = cx.global::<Theme>();
        let p = theme.palette();
        let t = theme.terminal_colors().background;
        let body = Rgba8::rgb(t.0, t.1, t.2);
        let dragging_runbook = self.runbook_drag.is_some();
        let root = div()
            .debug_selector(|| "nexus-page".to_string())
            .id("nexus-page")
            .size_full()
            .track_focus(&self.focus)
            .when(dragging_runbook, |d| {
                d.on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.runbook_drag_move(e, cx)))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.runbook_drag_end(cx)))
            });
        if let Some((pane, session)) = self.fullscreen.as_ref().and_then(|f| Some((self.tabs.position(f.session)?.0, f.session))) {
            let label = self.workspace.session_target(session).map(|_| self.tab_title(session)).unwrap_or_default();
            let overlay = self.fullscreen_overlay(label, p, cx);
            let command = self.command_pane_overlay(p, cx);
            let room = if command.is_some() { PANE_ROOM } else { 0.0 };
            let picker = self.node_picker(p, cx);
            return root.relative().flex().pb(px(room)).child(self.pane_body(pane, p, cx)).children(command).children(picker).child(overlay);
        }
        if self.runbook_visible
            && let Some(sidebar) = self.runbook.clone()
        {
            let names = self.synced_names();
            if sidebar.read(cx).synced_names != names {
                sidebar.update(cx, |s, cx| {
                    s.synced_names = names;
                    cx.notify();
                });
            }
        }
        let docked = self.runbook_docked(window, p, cx);
        if self.tabs.left().is_empty() && self.tabs.right().is_empty() {
            return root.flex().flex_row().child(div().flex_1().min_w_0().h_full().child(empty_state(p))).children(docked);
        }
        let style = self.tab_style();
        let panes = if self.tabs.is_split() {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .child(self.pane_body(Pane::Left, p, cx))
                .child(div().w(px(1.0)).h_full().bg(p.input_border.hsla()))
                .child(self.pane_body(Pane::Right, p, cx))
        } else {
            div().flex_1().min_h_0().flex().child(self.pane_body(Pane::Left, p, cx))
        };
        let command = self.command_pane_overlay(p, cx);
        let room = if command.is_some() { PANE_ROOM } else { 0.0 };
        let picker = self.node_picker(p, cx);
        let panes = div().relative().flex_1().min_h_0().flex().flex_col().child(panes.pb(px(room))).children(command).children(picker);
        let main = div().flex_1().min_w_0().h_full().flex().flex_col().child(self.tab_bar(style, p, body, cx)).child(panes).children(self.status_bar(p, cx));
        root.flex().flex_row().child(main).children(docked)
    }
}

impl NexusView {
    /// The sidebar docked beside the page: its drag handle and the framed panel.
    /// Empty when it is hidden.
    fn runbook_docked(&mut self, window: &Window, p: &AppPalette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.runbook_visible {
            return None;
        }
        let sidebar = self.runbook.clone()?;
        let width = self.runbook_shown_width(window);
        Some(
            div()
                .id("runbook-dock")
                .debug_selector(|| "runbook-dock".to_string())
                .flex_shrink_0()
                .h_full()
                .flex()
                .flex_row()
                .child(self.runbook_handle(p, cx))
                .child(div().w(px(width)).h_full().pt(px(3.0)).pb(px(3.0)).pr(px(3.0)).child(sidebar))
                .into_any_element(),
        )
    }
}

impl NexusView {
    /// `_buildBottomStatusBar`: the bar of the active session, else of the
    /// first tab there is.
    fn status_bar(&self, p: &AppPalette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self
            .shown(self.tabs.effective_pane())
            .or_else(|| self.shown(Pane::Left))
            .or_else(|| self.shown(Pane::Right))?;
        let target = self.workspace.session_target(session)?;
        let font_size = {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            settings.get().status_bar_font_size
        };
        let state = bar_state(self.workspace.status(session).as_ref());
        let log = self.workspace.log_path(session).map(|path| path.to_string_lossy().into_owned());
        // The bar's width is known at paint; a change lays it out again.
        let measured = self.bar_width.clone();
        let width = measured.get();
        let view = cx.entity_id();
        let sizer = canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                if width != measured.get() {
                    measured.set(width);
                    cx.defer(move |cx| cx.notify(view));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let open = self.command_pane_visible();
        let count = if open { self.command_targets().len() } else { 0 };
        let this = cx.entity().downgrade();
        let broadcast = broadcast_control(open, count, font_size, p, move |window, cx| {
            let _ = this.update(cx, |v, cx| v.toggle_command_pane(window, cx));
        });
        Some(
            div()
                .flex_shrink_0()
                .relative()
                .child(sizer)
                .child(render_status_bar(state, &target, log, font_size, width, broadcast, p))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{Entity, TestAppContext, VisualTestContext};
    use nexus_core::agents::{AgentInfo, AgentKind, AgentState};
    use nexus_core::paths::AppPaths;
    use nexus_core::settings::{AppTheme, TerminalThemeMode};
    use nexus_core::workspace::WorkspaceConfig;

    use super::*;
    use crate::agents::look::{SPIN_STEPS, SPIN_TICK};
    use crate::shell::root::Root;

    const LOCAL: &str = "sess_local_default";

    fn root_window(cx: &mut TestAppContext) -> (Entity<Root>, &mut VisualTestContext) {
        // One home per test: tests run in parallel.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("nexus-view-test-{}-{n}", std::process::id()));
        let workspace = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(&home, &home.join("Documents")),
            prompter: Arc::new(nexus_core::known_hosts::RejectAll),
            runtime: None,
        });
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::FollowAppTheme });
        });
        // Real sessions run on the workspace's own threads.
        cx.executor().allow_parking();
        let (root, cx) = cx.add_window_view(|window, cx| Root::new(workspace, "Test".into(), window, cx));
        root.update_in(cx, |r, window, cx| window.focus(r.focus_handle(), cx));
        (root, cx)
    }

    fn nexus(root: &Entity<Root>, cx: &mut VisualTestContext) -> Entity<NexusView> {
        root.read_with(cx, |r, _| r.nexus().clone())
    }

    fn titles(view: &Entity<NexusView>, pane: Pane, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |v, _| v.tabs().tabs(pane).iter().map(|t| t.title.clone()).collect())
    }

    fn open_count(root: &Entity<Root>, cx: &mut VisualTestContext) -> usize {
        root.read_with(cx, |r, _| r.workspace().open_sessions().len())
    }

    fn modals(root: &Entity<Root>, cx: &mut VisualTestContext) -> usize {
        root.read_with(cx, |r, _| r.modal_count())
    }

    /// Closes every tab and checks no session is left open.
    fn cleanup(root: &Entity<Root>, cx: &mut VisualTestContext) {
        let view = nexus(root, cx);
        view.update(cx, |v, cx| v.close_all(cx));
        assert_eq!(open_count(root, cx), 0, "no session leaks");
    }

    #[gpui::test]
    fn opening_a_profile_adds_a_tab_and_closing_it_closes_the_session(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).expect("opened");
        assert_eq!(titles(&view, Pane::Left, cx), ["LOCAL"]);
        assert_eq!(open_count(&root, cx), 1);
        view.update(cx, |v, cx| v.close_tab(id, cx));
        assert!(titles(&view, Pane::Left, cx).is_empty());
        assert_eq!(open_count(&root, cx), 0);
    }

    fn tab_bounds(i: usize, cx: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
        cx.debug_bounds(Box::leak(format!("nexus-tab-{i}").into_boxed_str())).expect("the tab")
    }

    fn claude(state: AgentState, title: &str) -> Option<AgentInfo> {
        Some(AgentInfo { kind: AgentKind::Claude, state, title: Some(title.into()) })
    }

    /// The text of the first tab, once the events so far were heard.
    fn first_text(view: &Entity<NexusView>, cx: &mut VisualTestContext) -> String {
        cx.run_until_parked();
        view.read_with(cx, |v, _| v.tab_text(&v.tabs().left()[0]))
    }

    #[gpui::test]
    fn an_agent_names_its_tab_and_leaves_the_session_name(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        assert_eq!(first_text(&view, cx), "LOCAL");
        let icon: &'static str = Box::leak(format!("nexus-tab-agent-{}", id.0).into_boxed_str());
        assert!(cx.debug_bounds(icon).is_none());

        ws.pin_agent(id, claude(AgentState::Working, "Release build"));
        assert_eq!(first_text(&view, cx), "Release build");
        assert_eq!(f32::from(cx.debug_bounds(icon).expect("the agent's icon").size.width), 14.0);
        assert_eq!(titles(&view, Pane::Left, cx), ["LOCAL"]);
        view.update(cx, |v, cx| v.duplicate(id, cx)).unwrap();
        assert_eq!(titles(&view, Pane::Left, cx), ["LOCAL", "LOCAL #2"]);

        ws.pin_agent(id, None);
        assert_eq!(first_text(&view, cx), "LOCAL");
        assert!(cx.debug_bounds(icon).is_none());
        cleanup(&root, cx);
    }

    /// Where something that belongs to the session `id` was drawn.
    fn drawn(what: &str, id: SessionId, cx: &mut VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
        cx.run_until_parked();
        cx.debug_bounds(Box::leak(format!("{what}-{}", id.0).into_boxed_str()))
    }

    #[gpui::test]
    fn the_ring_of_a_working_agent_is_before_the_close_button(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        assert!(drawn("nexus-tab-status", id, cx).is_none());
        ws.pin_agent(id, claude(AgentState::Working, "Release build"));
        let ring = drawn("nexus-tab-ring", id, cx).expect("the ring");
        let icon = drawn("nexus-tab-agent", id, cx).expect("the icon");
        let close = cx.debug_bounds("nexus-tab-close-0").expect("the close button");
        assert!(icon.right() < ring.left() && ring.right() <= close.left(), "{icon:?} {ring:?} {close:?}");
        let place = drawn("nexus-tab-status", id, cx).expect("its place");
        ws.pin_agent(id, claude(AgentState::Waiting, "Release build"));
        assert!(drawn("nexus-tab-ring", id, cx).is_none() && drawn("nexus-tab-dot", id, cx).is_some());
        // The place stays, so the tab does not change with the state.
        ws.pin_agent(id, claude(AgentState::Idle, "Release build"));
        assert_eq!(drawn("nexus-tab-status", id, cx), Some(place));
        assert!(drawn("nexus-tab-ring", id, cx).is_none() && drawn("nexus-tab-dot", id, cx).is_none());
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn an_agent_has_a_line_above_its_terminal(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        assert!(drawn("agent-head", id, cx).is_none());
        ws.pin_agent(id, claude(AgentState::Working, "Release build"));
        let head = drawn("agent-head", id, cx).expect("the line");
        let ring = drawn("agent-head-ring", id, cx).expect("its ring");
        let page = cx.debug_bounds("nexus-page").expect("the page");
        assert_eq!(f32::from(head.top() - page.top()), STRIP_HEIGHT);
        assert_eq!((head.left(), head.right()), (page.left(), page.right()));
        assert!(head.right() - ring.right() <= px(14.0), "at the right end: {ring:?} in {head:?}");
        // The whole screen is the terminal's.
        view.update_in(cx, |v, window, cx| v.toggle_session_fullscreen(Some(id), window, cx));
        assert!(drawn("agent-head", id, cx).is_none());
        view.update_in(cx, |v, window, cx| v.exit_fullscreen(window, cx));
        assert!(drawn("agent-head", id, cx).is_some());
        ws.pin_agent(id, None);
        assert!(drawn("agent-head", id, cx).is_none());
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn the_ring_turns_only_while_an_agent_works(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        let step = |times: u32, cx: &mut VisualTestContext| {
            cx.run_until_parked();
            for _ in 0..times {
                cx.executor().advance_clock(SPIN_TICK);
                cx.run_until_parked();
            }
            view.read_with(cx, |v, _| v.spin_step())
        };
        ws.pin_agent(id, claude(AgentState::Waiting, "x"));
        assert_eq!(step(3, cx), 0);
        ws.pin_agent(id, claude(AgentState::Working, "x"));
        assert_eq!(step(3, cx), 3);
        // More news of it does not make it turn faster.
        ws.pin_agent(id, claude(AgentState::Working, "y"));
        assert_eq!(step(2, cx), 5);
        assert_eq!(step(u32::from(SPIN_STEPS) - 5, cx), 0, "a whole turn");
        assert_eq!(step(2, cx), 2);
        ws.pin_agent(id, claude(AgentState::Idle, "x"));
        assert_eq!(step(1, cx), 0);
        assert_eq!(step(8, cx), 0);
        // It starts again, and ends with the tab.
        ws.pin_agent(id, claude(AgentState::Working, "x"));
        assert_eq!(step(2, cx), 2);
        view.update(cx, |v, cx| v.close_tab(id, cx));
        assert_eq!(step(1, cx), 0);
        cleanup(&root, cx);
    }

    /// An agent that finishes there does so in silence.
    #[gpui::test]
    fn a_session_is_looked_at_only_when_it_is_before_the_user(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let [a, b, c] = [(); 3].map(|_| view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap());
        let seen = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            root.update_in(cx, |r, window, cx| [a, b, c].map(|id| r.is_looked_at(id, window, cx)))
        };
        cx.update(|window, _| window.activate_window());
        assert_eq!(seen(cx), [false, false, true], "the tab in front");
        view.update(cx, |v, cx| {
            v.toggle_split(cx);
            v.tabs.move_tab(c, Pane::Right, 0);
        });
        let both = seen(cx);
        assert_eq!(both.iter().filter(|s| **s).count(), 2, "both halves: {both:?}");
        view.update_in(cx, |v, window, cx| v.toggle_session_fullscreen(Some(b), window, cx));
        assert_eq!(seen(cx), [false, true, false], "fullscreen hides the rest");
        view.update_in(cx, |v, window, cx| v.exit_fullscreen(window, cx));
        assert_eq!(seen(cx), both);
        root.update(cx, |r, cx| r.select_page(crate::shell::root::Page::Settings, cx));
        assert_eq!(seen(cx), [false; 3], "another page");
        root.update(cx, |r, cx| r.select_page(crate::shell::root::Page::Nexus, cx));
        assert_eq!(seen(cx), both);
        cx.deactivate_window();
        assert_eq!(seen(cx), [false; 3], "another program");
        cleanup(&root, cx);
    }

    /// The times in the panel move on though no agent does anything, and
    /// nothing is drawn for them once the last agent is gone.
    #[gpui::test]
    fn the_times_are_drawn_anew_only_while_there_is_an_agent(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        ws.pin_agent(id, claude(AgentState::Idle, "x"));
        cx.run_until_parked();
        let drawn = Rc::new(Cell::new(0));
        let count = drawn.clone();
        let _watch = cx.update(|_, cx| cx.observe(&view, move |_, _| count.set(count.get() + 1)));
        let after = |time: Duration, cx: &mut VisualTestContext| {
            drawn.set(0);
            cx.executor().advance_clock(time);
            cx.run_until_parked();
            drawn.get()
        };
        assert_eq!(after(AGE_TICK / 2, cx), 0);
        assert_eq!(after(AGE_TICK / 2, cx), 1);
        assert_eq!(after(AGE_TICK, cx), 1);
        // More news of it does not start a second clock.
        ws.pin_agent(id, claude(AgentState::Waiting, "y"));
        cx.run_until_parked();
        assert_eq!(after(AGE_TICK, cx), 1);
        ws.pin_agent(id, None);
        cx.run_until_parked();
        after(AGE_TICK, cx);
        assert_eq!(after(AGE_TICK * 3, cx), 0);
        ws.pin_agent(id, claude(AgentState::Idle, "x"));
        cx.run_until_parked();
        assert_eq!(after(AGE_TICK, cx), 1, "it starts again");
        cleanup(&root, cx);
    }

    // 'few tabs keep the set width, + right after the last one'
    #[gpui::test]
    fn few_tabs_keep_the_set_width_and_plus_follows_the_last_one(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        for _ in 0..3 {
            view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        }
        cx.run_until_parked();
        let (first, last) = (tab_bounds(0, cx), tab_bounds(2, cx));
        assert_eq!(f32::from(first.size.width), 200.0);
        assert_eq!(f32::from(last.left() - first.left()), 400.0);
        let plus = cx.debug_bounds("nexus-new-tab").expect("the + button");
        assert_eq!(plus.left(), last.right());
        assert_eq!(f32::from(plus.size.width), 36.0);
        // The close button sits at the right edge of a fixed-width tab.
        let close = cx.debug_bounds("nexus-tab-close-2").expect("the close button");
        assert!(close.right() > last.right() - px(16.0));
        cleanup(&root, cx);
    }

    // 'in a real strip a hovered attached tab keeps every tab where it was':
    // the hover area is the tab's whole slot, so the pill a hovered attached
    // tab turns into (2 px lower, 2 px shorter) cannot slip from under the
    // pointer and flicker.
    #[gpui::test]
    fn a_hovered_attached_tab_keeps_its_hover_area(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let store = root.read_with(cx, |r, _| r.workspace().settings());
        nexus_core::settings::SettingsStore::update_blocking(&store, |s| s.nexus_tab_style = TabStyle::Attached).ok();
        let first = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let before = tab_bounds(0, cx);
        assert_eq!(f32::from(before.size.height), 36.0, "the slot is the strip's height");
        assert_eq!(f32::from(before.size.width), 200.0);
        // The top edge of the inactive tab: inside the idle tab, above the pill.
        let at = gpui::point(before.center().x, before.top() + px(6.5));
        for _ in 0..3 {
            cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
            cx.run_until_parked();
            assert_eq!(view.read_with(cx, |v, _| v.hovered), Some(first), "the hover holds");
        }
        assert_eq!(tab_bounds(0, cx), before);
        cleanup(&root, cx);
    }

    // 'many tabs shrink to fit and + stays on screen', with a wide setting
    // in place of many sessions.
    #[gpui::test]
    fn tabs_share_the_strip_once_the_set_width_does_not_fit(cx: &mut TestAppContext) {
        use crate::nexus::tab_strip::tab_width;
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let store = root.read_with(cx, |r, _| r.workspace().settings());
        nexus_core::settings::SettingsStore::update_blocking(&store, |s| s.nexus_tab_width = 1500).ok();
        for _ in 0..3 {
            view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        }
        cx.run_until_parked();
        let strip = cx.debug_bounds("nexus-tab-list").expect("the strip");
        let pad = crate::nexus::tab_strip::list_pad_left(nexus_core::settings::Settings::default().nexus_tab_style);
        let expected = tab_width(1500, f32::from(strip.size.width), 3, pad).unwrap();
        assert!(expected < 1500.0 && expected > 110.0, "{expected}");
        let (first, last) = (tab_bounds(0, cx), tab_bounds(2, cx));
        // Layout snaps to half pixels.
        assert!((f32::from(first.size.width) - expected).abs() <= 0.5, "{:?} vs {expected}", first.size.width);
        let plus = cx.debug_bounds("nexus-new-tab").expect("the + button");
        assert!(f32::from(plus.left() - last.right()).abs() < 0.01);
        assert!(plus.right() <= strip.right(), "+ stays inside the strip");
        // Auto: a tab is as wide as its label.
        nexus_core::settings::SettingsStore::update_blocking(&store, |s| s.nexus_tab_width = 0).ok();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(f32::from(tab_bounds(0, cx).size.width) < 110.0);
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn an_unknown_profile_opens_nothing(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        assert_eq!(view.update(cx, |v, cx| v.open_profile("nope", cx)), None);
        assert!(titles(&view, Pane::Left, cx).is_empty());
    }

    #[gpui::test]
    fn duplicates_are_numbered_and_placed_after_their_group(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let first = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        view.update(cx, |v, cx| v.open_profile(LOCAL, cx));
        view.update(cx, |v, cx| v.duplicate(first, cx));
        // `duplicateInsertIndex`: after the last lower-numbered tab of the group.
        assert_eq!(titles(&view, Pane::Left, cx), ["LOCAL", "LOCAL", "LOCAL #2"]);
        assert_eq!(view.read_with(cx, |v, _| v.tabs().active(Pane::Left)), Some(2));
        assert_eq!(open_count(&root, cx), 3);
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn close_others_closes_their_sessions(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        view.update(cx, |v, cx| v.duplicate(a, cx));
        view.update(cx, |v, cx| v.duplicate(a, cx));
        view.update(cx, |v, cx| v.close_others(a, cx));
        assert_eq!(titles(&view, Pane::Left, cx), ["LOCAL"]);
        assert_eq!(open_count(&root, cx), 1);
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn close_all_asks_first(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        view.update(cx, |v, cx| v.duplicate(a, cx));
        view.update_in(cx, |v, window, cx| v.confirm_close_all(window, cx));
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 1);
        assert_eq!(open_count(&root, cx), 2, "nothing closes before the answer");
        let ok = cx.debug_bounds("confirm-ok").expect("Close All button").center();
        cx.simulate_click(ok, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(open_count(&root, cx), 0);
        assert!(titles(&view, Pane::Left, cx).is_empty());
    }

    #[gpui::test]
    fn split_opens_from_the_right_plus_and_merges_back(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        view.update(cx, |v, cx| v.open_profile(LOCAL, cx));
        view.update(cx, |v, cx| v.toggle_split(cx));
        assert!(view.read_with(cx, |v, _| v.tabs().is_split()));
        view.update(cx, |v, cx| v.open_profile_in(LOCAL, Pane::Right, cx));
        // connectSessionProfile without toRightPane: the left pane, split or not.
        view.update(cx, |v, cx| v.open_profile(LOCAL, cx));
        assert_eq!(titles(&view, Pane::Left, cx).len(), 2);
        assert_eq!(titles(&view, Pane::Right, cx).len(), 1);
        view.update(cx, |v, cx| v.toggle_split(cx));
        assert_eq!(titles(&view, Pane::Left, cx).len(), 3);
        assert!(!view.read_with(cx, |v, _| v.tabs().is_split()));
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn a_session_closed_by_the_workspace_drops_its_tab(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        root.read_with(cx, |r, _| r.workspace().close_session(id));
        cx.run_until_parked();
        assert!(titles(&view, Pane::Left, cx).is_empty());
    }

    #[gpui::test]
    fn tab_keys_drive_the_tabs(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        view.update(cx, |v, cx| v.duplicate(a, cx));
        let b = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        view.update(cx, |v, cx| v.duplicate(b, cx));
        // LOCAL, LOCAL #2, LOCAL, LOCAL #3; the last one is active.
        let active = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.tabs().active(Pane::Left));
        assert_eq!(active(cx), Some(3));
        cx.simulate_keystrokes("ctrl-tab");
        assert_eq!(active(cx), Some(0));
        cx.simulate_keystrokes("ctrl-pageup");
        assert_eq!(active(cx), Some(3));
        cx.simulate_keystrokes("ctrl-shift-t");
        assert_eq!(active(cx), Some(2));
        cx.simulate_keystrokes("alt-shift-2");
        assert_eq!(active(cx), Some(1));
        cx.simulate_keystrokes("ctrl-w");
        assert_eq!(titles(&view, Pane::Left, cx), ["LOCAL", "LOCAL", "LOCAL #3"]);
        assert_eq!(open_count(&root, cx), 3);
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn quick_connect_opens_the_chosen_session_as_a_tab(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        cx.simulate_keystrokes("ctrl-space");
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 1);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 0);
        assert_eq!(titles(&view, Pane::Left, cx), ["LOCAL"]);
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn enter_in_the_sessions_dialog_connects_and_closes_it(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        root.update_in(cx, |r, window, cx| r.open_sessions_dialog(window, cx));
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 1);
        // The seeded LOCAL session is the only row; select it, then Enter.
        cx.simulate_keystrokes("down");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 0);
        assert_eq!(titles(&view, Pane::Left, cx), ["LOCAL"]);
        cleanup(&root, cx);
    }

    fn terminal(view: &Entity<NexusView>, id: SessionId, cx: &mut VisualTestContext) -> Entity<TerminalView> {
        view.read_with(cx, |v, _| v.terminal(id).cloned()).expect("the tab has a terminal")
    }

    /// `ssh_tab_view_foreground_test.dart`: only the shown tab is foreground.
    #[gpui::test]
    fn only_the_shown_tab_is_a_foreground_terminal(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let b = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let active = |id, cx: &mut VisualTestContext| terminal(&view, id, cx).read_with(cx, |t, _| t.is_active());
        assert!(!active(a, cx));
        assert!(active(b, cx));
        cx.simulate_keystrokes("ctrl-tab");
        cx.run_until_parked();
        assert!(active(a, cx));
        assert!(!active(b, cx));
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn alt_h_focuses_the_active_terminal(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        root.update_in(cx, |r, window, cx| window.focus(r.focus_handle(), cx));
        cx.simulate_keystrokes("alt-h");
        cx.run_until_parked();
        let t = terminal(&view, a, cx);
        assert!(cx.update(|window, cx| t.read(cx).focus_handle().is_focused(window)));
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn the_terminal_resizes_its_session_to_the_grid(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        cx.refresh().unwrap();
        cx.run_until_parked();
        let size = root.read_with(cx, |r, _| r.workspace().terminal(a).unwrap().size());
        assert_ne!(size, OPEN_GRID, "the session takes the real grid");
        cleanup(&root, cx);
    }

    /// `terminal_font_size_settings_test.dart`: the terminal follows the
    /// font size setting, and a settings change resets the tab's zoom.
    #[gpui::test]
    fn terminal_font_size_follows_settings_and_zoom_is_per_tab(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let t = terminal(&view, a, cx);
        let size = |cx: &mut VisualTestContext| t.read_with(cx, |t, _| t.font_size());
        assert_eq!(size(cx), 14.0);
        cx.simulate_keystrokes("ctrl-shift-=");
        assert_eq!(size(cx), 15.0);
        cx.simulate_keystrokes("ctrl--");
        cx.simulate_keystrokes("ctrl--");
        assert_eq!(size(cx), 13.0);
        // Plain Ctrl+0 belongs to the global handler (focus sidebar).
        cx.simulate_keystrokes("ctrl-0");
        assert_eq!(size(cx), 13.0);
        // Ctrl+Shift+0 does reach the terminal and resets (`_zoomReset`);
        // Ctrl+0 moved focus to the sidebar, so take it back first.
        cx.simulate_keystrokes("alt-h");
        cx.simulate_keystrokes("ctrl-shift-0");
        assert_eq!(size(cx), 14.0);
        cx.simulate_keystrokes("ctrl--");
        assert_eq!(size(cx), 13.0);
        let store = root.read_with(cx, |r, _| r.workspace().settings());
        nexus_core::settings::SettingsStore::update_blocking(&store, |s| s.nexus_terminal_font_size = 18.0).ok();
        t.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(size(cx), 18.0);
        cleanup(&root, cx);
    }

    /// Waits in real time (the session runs on its own threads) until `f`
    /// holds for the terminal view.
    fn wait_for(t: &Entity<TerminalView>, cx: &mut VisualTestContext, what: &str, f: impl Fn(&TerminalView) -> bool) {
        for _ in 0..400 {
            cx.run_until_parked();
            if t.read_with(cx, |t, _| f(t)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out waiting for {what}");
    }

    fn wait_until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
        for _ in 0..400 {
            cx.run_until_parked();
            if f(cx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out waiting for {what}");
    }

    /// Types `exit` (again every 2 s: a shell that has just started may
    /// drop input that arrives before its prompt) until `f` holds.
    fn exit_until(
        ws: &Workspace,
        id: SessionId,
        cx: &mut VisualTestContext,
        what: &str,
        mut f: impl FnMut(&mut VisualTestContext) -> bool,
    ) {
        let mut n = 0;
        wait_until(cx, what, |cx| {
            if n % 80 == 0 {
                ws.send_command(&[id], "exit");
            }
            n += 1;
            f(cx)
        });
    }

    /// `ssh_tab_view.dart`: a shell that ends after connecting gets the
    /// overlay with Close Tab chosen; R restarts in the same tab, Enter runs
    /// the chosen button.
    #[gpui::test]
    fn exit_stops_the_tab_r_restarts_and_enter_closes(cx: &mut TestAppContext) {
        use crate::terminal::end_overlay::EndChoice;
        use crate::terminal::view::TabPhase;
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let t = terminal(&view, id, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let ended = |t: &TerminalView| matches!(t.phase(), TabPhase::Ended { end: Some(_), error: None });
        let choice = |cx: &mut VisualTestContext| t.read_with(cx, |t, _| t.end_choice());
        wait_for(&t, cx, "connected", |t| *t.phase() == TabPhase::Connected);
        exit_until(&ws, id, cx, "ended", |cx| t.read_with(cx, |t, _| ended(t)));
        cx.run_until_parked();
        assert_eq!(choice(cx), EndChoice::CloseTab);
        assert!(cx.debug_bounds("session-end-restart").is_some() && cx.debug_bounds("session-end-close").is_some());
        assert!(cx.debug_bounds("session-end-error").is_none(), "no error box after a normal end");
        cx.simulate_keystrokes("x");
        assert!(t.read_with(cx, |t, _| ended(t)), "other keys do nothing");
        // Arrows and Tab move the choice; hovering a button chooses it.
        cx.simulate_keystrokes("left");
        assert_eq!(choice(cx), EndChoice::Restart);
        cx.simulate_keystrokes("tab");
        assert_eq!(choice(cx), EndChoice::CloseTab);
        let restart = cx.debug_bounds("session-end-restart").unwrap().center();
        cx.simulate_mouse_move(restart, None, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(choice(cx), EndChoice::Restart);
        cx.simulate_keystrokes("right");
        assert_eq!(choice(cx), EndChoice::CloseTab);
        cx.simulate_keystrokes("r");
        assert!(!t.read_with(cx, |t, _| ended(t)), "R restarted");
        wait_for(&t, cx, "connected again", |t| *t.phase() == TabPhase::Connected);
        assert!(cx.debug_bounds("session-end-restart").is_none(), "the overlay is gone");
        assert_eq!(titles(&view, Pane::Left, cx), ["LOCAL"], "restarted in the same tab");
        exit_until(&ws, id, cx, "ended again", |cx| t.read_with(cx, |t, _| ended(t)));
        cx.run_until_parked();
        assert_eq!(choice(cx), EndChoice::CloseTab, "every end starts on Close Tab");
        // Enter with Restart chosen restarts; with Close Tab it closes.
        cx.simulate_keystrokes("left enter");
        assert!(!t.read_with(cx, |t, _| ended(t)), "Enter ran Restart");
        wait_for(&t, cx, "connected a third time", |t| *t.phase() == TabPhase::Connected);
        exit_until(&ws, id, cx, "ended a third time", |cx| t.read_with(cx, |t, _| ended(t)));
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(titles(&view, Pane::Left, cx).is_empty());
        assert_eq!(open_count(&root, cx), 0);
    }

    // 'nexus_bottom_status_bar': under the panes while a tab is open.
    #[gpui::test]
    fn the_status_bar_shows_under_the_terminals_while_a_tab_is_open(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("nexus-status-bar").is_none(), "no tab, no bar");
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let bar = cx.debug_bounds("nexus-status-bar").expect("the bar");
        let page = cx.debug_bounds("nexus-page").expect("the page");
        assert_eq!(f32::from(bar.size.height), 26.0);
        assert_eq!((bar.left(), bar.right(), bar.bottom()), (page.left(), page.right(), page.bottom()));
        // The local shell is always there: no dot and no Connected (owner,
        // 2026-12-22), only `Local Shell`.
        assert!(cx.debug_bounds("nexus-status-dot").is_none());
        assert!(cx.debug_bounds("nexus-status-state").is_none());
        // Wide enough for everything; the Log badge goes with a log file.
        assert!(cx.debug_bounds("nexus-status-target").is_some());
        assert!(cx.debug_bounds("nexus-status-encoding").is_some());
        let logged = root.read_with(cx, |r, _| r.workspace().log_path(id).is_some());
        assert_eq!(cx.debug_bounds("nexus-status-log").is_some(), logged);
        // A larger font makes the bar taller.
        let store = root.read_with(cx, |r, _| r.workspace().settings());
        nexus_core::settings::SettingsStore::update_blocking(&store, |s| s.status_bar_font_size = 17.25).ok();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(f32::from(cx.debug_bounds("nexus-status-bar").unwrap().size.height), 39.0);
        cleanup(&root, cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("nexus-status-bar").is_none());
    }

    // The Settings page writes the size; nothing tells the Nexus page, which
    // reads the settings when it draws.
    #[gpui::test]
    fn a_size_stepped_on_the_settings_page_reaches_the_status_bar(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(f32::from(cx.debug_bounds("nexus-status-bar").expect("the bar").size.height), 26.0);
        let settings = root.read_with(cx, |r, _| r.settings_page().clone());
        settings.update(cx, |page, cx| {
            for _ in 0..11 {
                page.step_status_bar_font_size(true, cx);
            }
        });
        cx.run_until_parked();
        assert_eq!(root.read_with(cx, |r, _| r.workspace().settings().lock().unwrap().get().status_bar_font_size), 17.0);
        assert!(f32::from(cx.debug_bounds("nexus-status-bar").unwrap().size.height) > 26.0);
        cleanup(&root, cx);
        cx.run_until_parked();
    }

    /// A tab's terminal view is made when the tab is first shown. A session
    /// that connected and ended before that still gets the overlay (Dart
    /// keeps every tab mounted, so it always saw the connection).
    #[gpui::test]
    fn a_tab_whose_session_ended_in_the_background_gets_the_overlay(cx: &mut TestAppContext) {
        use crate::terminal::view::TabPhase;
        use nexus_core::connection::ConnectionStatus;
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        // Both opened before a frame: the first one is never shown.
        let first = view.update(cx, |v, cx| {
            let first = v.open_profile(LOCAL, cx).unwrap();
            v.open_profile(LOCAL, cx).unwrap();
            first
        });
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.terminal(first).is_none()), "no view for the hidden tab yet");
        wait_until(cx, "connected", |_| matches!(ws.status(first), Some(ConnectionStatus::Connected { .. })));
        exit_until(&ws, first, cx, "ended", |_| matches!(ws.status(first), Some(ConnectionStatus::Stopped { .. })));
        view.update(cx, |v, cx| v.select_number(1, cx));
        cx.run_until_parked();
        let t = terminal(&view, first, cx);
        assert!(
            t.read_with(cx, |t, _| matches!(t.phase(), TabPhase::Ended { end: Some(_), error: None })),
            "{:?}",
            t.read_with(cx, |t, _| t.phase().clone())
        );
        assert!(cx.debug_bounds("session-end-close").is_some());
        cleanup(&root, cx);
    }

    fn screen_text(ws: &Workspace, id: SessionId) -> String {
        ws.runtime()
            .block_on(ws.read_text(id, nexus_core::terminal::TextScope::ScreenAndScrollback))
            .unwrap_or_default()
    }

    fn connected_tab(cx: &mut TestAppContext) -> (Entity<Root>, &mut VisualTestContext, Workspace, SessionId, Entity<TerminalView>) {
        use crate::terminal::view::TabPhase;
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let t = terminal(&view, id, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        wait_for(&t, cx, "connected", |t| *t.phase() == TabPhase::Connected);
        (root, cx, ws, id, t)
    }

    // 'cancelling the dialog writes nothing'
    #[gpui::test]
    fn a_cancelled_save_dialog_writes_nothing(cx: &mut TestAppContext) {
        let (root, cx, ws, id, t) = connected_tab(cx);
        t.update_in(cx, |t, window, cx| t.save_output(window, cx));
        wait_until(cx, "the save dialog", |cx| cx.did_prompt_for_new_path());
        let logs = ws.output_dialog_dir();
        let mut started_in = None;
        cx.simulate_new_path_selection(|dir| {
            started_in = Some(dir.to_path_buf());
            None
        });
        cx.run_until_parked();
        assert_eq!(started_in, Some(logs), "the dialog starts in the logs folder");
        std::thread::sleep(Duration::from_millis(200));
        let text = screen_text(&ws, id);
        assert!(!text.contains("Terminal output saved") && !text.contains("Failed to save"), "{text}");
        cleanup(&root, cx);
    }

    // 'saves the buffer to the picked file and reports it in the terminal'
    #[gpui::test]
    fn save_output_writes_the_picked_file_and_reports_above_the_prompt(cx: &mut TestAppContext) {
        let (root, cx, ws, id, t) = connected_tab(cx);
        ws.write_local(id, "kept-line-for-the-file\r\n");
        // The shell echoes it on its own thread: save once it is on the screen.
        wait_until(cx, "the echo", |_| screen_text(&ws, id).contains("kept-line-for-the-file"));
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("nexus-save-test-{}-{n}", std::process::id()));
        let picked = dir.join("out");
        t.update_in(cx, |t, window, cx| t.save_output(window, cx));
        wait_until(cx, "the save dialog", |cx| cx.did_prompt_for_new_path());
        let answer = picked.clone();
        cx.simulate_new_path_selection(move |_| Some(answer));
        let file = dir.join("out.log");
        // `fs::write` makes the file before it fills it: wait for the text.
        wait_until(cx, "the file", |_| std::fs::read_to_string(&file).is_ok_and(|t| t.contains("kept-line-for-the-file")));
        assert!(std::fs::read_to_string(&file).unwrap().contains("kept-line-for-the-file"));
        let mut text = String::new();
        wait_until(cx, "the notice", |_| {
            text = screen_text(&ws, id);
            text.contains("Terminal output saved to")
        });
        assert!(text.contains("\u{2714} Terminal output saved to"), "{text}");
        assert!(root.read_with(cx, |r, _| r.toast_text().is_none()), "no toast for file actions");
        cleanup(&root, cx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 'pasting jumps back to the prompt'
    #[gpui::test]
    fn a_paste_returns_to_the_prompt(cx: &mut TestAppContext) {
        let (root, cx, ws, id, t) = connected_tab(cx);
        ws.write_local(id, &format!("{}filler-done\r\n", "filler\r\n".repeat(300)));
        wait_until(cx, "the filler", |_| screen_text(&ws, id).contains("filler-done"));
        let handle = ws.terminal(id).unwrap();
        handle.scroll(nexus_core::terminal::Scroll::Top);
        wait_until(cx, "scrolled up", |_| !handle.frame().at_bottom);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("rem".into()));
        assert!(t.update(cx, |t, cx| t.paste_clipboard(cx)));
        wait_until(cx, "back at the bottom", |_| handle.frame().at_bottom);
        cleanup(&root, cx);
    }

    /// A click on a button runs it.
    #[gpui::test]
    fn clicking_close_tab_on_the_overlay_closes_the_tab(cx: &mut TestAppContext) {
        use crate::terminal::view::TabPhase;
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let t = terminal(&view, id, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        wait_for(&t, cx, "connected", |t| *t.phase() == TabPhase::Connected);
        exit_until(&ws, id, cx, "ended", |cx| t.read_with(cx, |t, _| matches!(t.phase(), TabPhase::Ended { .. })));
        cx.run_until_parked();
        // The buttons sit in the middle of the pane, 36 px high, 10 px apart.
        let pane = cx.debug_bounds("session-end-overlay").expect("the overlay");
        let (restart, close) = (cx.debug_bounds("session-end-restart").unwrap(), cx.debug_bounds("session-end-close").unwrap());
        assert_eq!((f32::from(restart.size.height), f32::from(close.size.height)), (36.0, 36.0));
        assert_eq!(f32::from(close.left() - restart.right()), 10.0);
        let middle = (restart.left() + close.right()) / 2.0;
        assert!(f32::from(middle - pane.center().x).abs() <= 1.0);
        assert!(f32::from(restart.center().y - pane.center().y).abs() <= 1.0);
        cx.simulate_click(close.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(titles(&view, Pane::Left, cx).is_empty());
        assert_eq!(open_count(&root, cx), 0);
    }

    /// `nexus_auto_close_tab_on_disconnect`: the tab closes instead.
    #[gpui::test]
    fn auto_close_setting_closes_instead(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        nexus_core::settings::SettingsStore::update_blocking(&ws.settings(), |s| {
            s.nexus_auto_close_tab_on_disconnect = true
        })
        .unwrap();
        let view = nexus(&root, cx);
        let id = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        wait_until(cx, "connected", |_| {
            matches!(ws.status(id), Some(nexus_core::connection::ConnectionStatus::Connected { .. }))
        });
        exit_until(&ws, id, cx, "the tab to close", |cx| titles(&view, Pane::Left, cx).is_empty());
        assert_eq!(open_count(&root, cx), 0);
    }

    /// Ctrl+Q, Exit (`_quitNow`): the window goes at once, without waiting
    /// for the sessions. The exit flush then closes them and completes
    /// their logs within its limit.
    #[gpui::test]
    fn ctrl_q_exit_closes_the_window_at_once_and_the_logs_are_flushed_in_time(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        let b = view.update(cx, |v, cx| v.duplicate(a, cx)).unwrap();
        let logs: Vec<_> = [a, b].iter().map(|id| ws.log_path(*id).expect("logging is on by default")).collect();
        for id in [a, b] {
            wait_until(cx, "connected", |_| {
                matches!(ws.status(id), Some(nexus_core::connection::ConnectionStatus::Connected { .. }))
            });
        }
        ws.send_command(&[a, b], "echo NEXUS_EXIT_MARK_22");
        wait_until(cx, "the marker on screen", |_| {
            [a, b].iter().all(|id| {
                let text = ws.runtime().block_on(ws.read_text(*id, nexus_core::terminal::TextScope::Screen));
                text.is_some_and(|t| t.matches("NEXUS_EXIT_MARK_22").count() >= 2)
            })
        });
        root.update_in(cx, |r, window, cx| window.focus(r.focus_handle(), cx));
        cx.simulate_keystrokes("ctrl-q");
        cx.run_until_parked();
        assert_eq!(modals(&root, cx), 1);
        let ok = cx.debug_bounds("confirm-ok").expect("Exit button").center();
        cx.simulate_click(ok, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.windows().is_empty(), "the window is gone at once");
        assert_eq!(ws.open_sessions().len(), 2, "closing the sessions is left to the exit flush");

        // What `main` does once the last window is gone.
        let started = std::time::Instant::now();
        crate::shell::root::flush_for_exit(&ws);
        let took = started.elapsed();
        // The limit itself is exact; the slack is for a loaded machine.
        assert!(took < crate::shell::root::EXIT_FLUSH_LIMIT + Duration::from_secs(2), "bounded: {took:?}");
        assert_eq!(ws.open_sessions().len(), 0, "every session closed");
        for path in &logs {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            assert!(text.contains("NEXUS_EXIT_MARK_22"), "the log is complete before the process ends: {text:?}");
        }
    }

    fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
        cx.read_from_clipboard().and_then(|i| i.text())
    }

    /// `_handleKeyEvent`: Ctrl+C copies only while a selection is up, read
    /// live; once the engine drops the selection it goes to the program.
    #[gpui::test]
    fn ctrl_c_copies_a_selection_and_falls_through_once_it_is_gone(cx: &mut TestAppContext) {
        use crate::terminal::gestures::{ClipboardKey, clipboard_key};
        use nexus_core::terminal::input::Mods;
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let t = terminal(&view, a, cx);
        wait_for(&t, cx, "the shell prompt", |t| t.terminal().frame().lines.iter().any(|l| !l.runs.is_empty()));
        // Let the shell finish drawing its first screen.
        std::thread::sleep(Duration::from_millis(500));
        t.read_with(cx, |t, _| t.terminal().feed_local(b"marker-text\r\n".to_vec()));
        cx.simulate_keystrokes("ctrl-a");
        wait_for(&t, cx, "a selection", |t| t.has_selection());
        cx.simulate_keystrokes("ctrl-c");
        for _ in 0..200 {
            if clipboard(cx).is_some_and(|c| c.contains("marker-text")) {
                break;
            }
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(clipboard(cx).unwrap_or_default().contains("marker-text"), "Ctrl+C copied the selection");

        // The engine drops the selection when the program enters the alternate screen.
        t.read_with(cx, |t, _| t.terminal().feed_local(b"\x1b[?1049h".to_vec()));
        wait_for(&t, cx, "the selection to go", |t| !t.has_selection());
        let ctrl = Mods { ctrl: true, shift: false, alt: false, meta: false };
        assert_eq!(clipboard_key("c", ctrl, t.read_with(cx, |t, _| t.has_selection())), ClipboardKey::None);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("untouched".into()));
        cx.simulate_keystrokes("ctrl-c");
        cx.run_until_parked();
        assert_eq!(clipboard(cx).as_deref(), Some("untouched"), "no copy: ^C went to the program");
        cleanup(&root, cx);
    }

    /// A right click goes to a program that reports the mouse; otherwise
    /// it opens the context menu.
    #[gpui::test]
    fn right_click_opens_the_menu_only_without_mouse_reporting(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let a = view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
        cx.run_until_parked();
        let t = terminal(&view, a, cx);
        wait_for(&t, cx, "the shell prompt", |t| t.terminal().frame().lines.iter().any(|l| !l.runs.is_empty()));
        std::thread::sleep(Duration::from_millis(500));
        let right_click = |cx: &mut VisualTestContext| {
            let at = t.read_with(cx, |t, _| t.center());
            cx.simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::default());
            cx.simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::default());
            cx.run_until_parked();
        };
        t.read_with(cx, |t, _| t.terminal().feed_local(b"\x1b[?1000h".to_vec()));
        wait_for(&t, cx, "mouse reporting on", |t| t.terminal().frame().mouse_reporting);
        right_click(cx);
        assert_eq!(modals(&root, cx), 0, "the program got the click, no menu");
        t.read_with(cx, |t, _| t.terminal().feed_local(b"\x1b[?1000l".to_vec()));
        wait_for(&t, cx, "mouse reporting off", |t| !t.terminal().frame().mouse_reporting);
        right_click(cx);
        assert_eq!(modals(&root, cx), 1, "the context menu opened");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cleanup(&root, cx);
    }


    fn keys(cx: &mut VisualTestContext, keys: &str) {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn full(view: &Entity<NexusView>, cx: &mut VisualTestContext) -> bool {
        view.read_with(cx, |v, _| v.is_session_fullscreen())
    }

    #[gpui::test]
    fn ctrl_shift_enter_fills_the_screen_and_leaves_it(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        view.update(cx, |v, cx| v.open_profile(LOCAL, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("title-runbook").is_some());
        keys(cx, "ctrl-shift-enter");
        assert!(full(&view, cx));
        assert!(cx.update(|window, _| window.is_fullscreen()));
        assert!(cx.debug_bounds("title-runbook").is_none(), "no title bar");
        assert!(cx.debug_bounds("fullscreen-hint").is_some());
        keys(cx, "ctrl-shift-enter");
        assert!(!full(&view, cx));
        assert!(!cx.update(|window, _| window.is_fullscreen()));

        // F11 out of the window's fullscreen ends it too.
        keys(cx, "ctrl-shift-enter");
        keys(cx, "f11");
        assert!(!full(&view, cx));

        // So does another page.
        keys(cx, "ctrl-shift-enter");
        root.update(cx, |r, cx| r.select_page(crate::shell::root::Page::FileExplorer, cx));
        cx.run_until_parked();
        assert!(!full(&view, cx));
        assert!(!cx.update(|window, _| window.is_fullscreen()));
        cleanup(&root, cx);
    }

    #[gpui::test]
    fn the_title_bar_button_shows_and_hides_the_runbook(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        click(cx, "title-runbook");
        assert!(view.read_with(cx, |v, _| v.runbook_visible()));
        click(cx, "title-runbook");
        assert!(!view.read_with(cx, |v, _| v.runbook_visible()));
    }
    fn right_click_first_tab(cx: &mut VisualTestContext) {
        let list = cx.debug_bounds("nexus-tab-list").expect("the tab strip");
        let at = gpui::point(list.origin.x + px(30.0), list.origin.y + list.size.height / 2.0);
        cx.simulate_mouse_down(at, MouseButton::Right, gpui::Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn pick(root: &Entity<Root>, label: &str, cx: &mut VisualTestContext) {
        let labels = crate::widgets::menu::top_menu_labels(root, cx);
        let i = labels.iter().position(|l| l == label).unwrap_or_else(|| panic!("{label} in {labels:?}"));
        let at = cx.debug_bounds(Box::leak(format!("popup-menu-row-{i}").into_boxed_str())).expect("the menu row").center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_tab_menu_adds_the_session_to_a_group(cx: &mut TestAppContext) {
        use nexus_core::groups::GroupOp;
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).expect("a local shell opens");
        cx.run_until_parked();
        let id = ws.apply_group_ops(&[GroupOp::Create { name: "app".into(), sessions: vec![] }]).unwrap()[0].clone();
        let members = |ws: &Workspace| ws.groups().lock().unwrap().get(&id).map(|g| g.sessions.clone()).unwrap_or_default();
        right_click_first_tab(cx);
        pick(&root, "Add to group…", cx);
        assert_eq!(crate::widgets::menu::top_menu_labels(&root, cx), ["app", "---", "New group…"]);
        assert_eq!(crate::widgets::menu::top_menu_icon(&root, "app", cx), None);
        pick(&root, "app", cx);
        assert_eq!(members(&ws), [LOCAL]);
        right_click_first_tab(cx);
        pick(&root, "Add to group…", cx);
        assert_eq!(crate::widgets::menu::top_menu_icon(&root, "app", cx), Some(IconName::Check.file_path()));
        pick(&root, "app", cx);
        assert!(members(&ws).is_empty());
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn the_tab_menu_has_no_group_entry_in_the_old_file_mode(cx: &mut TestAppContext) {
        use nexus_core::sessions::manager::SessionManager;
        use nexus_core::sessions::model::SessionProfile;
        let (root, cx) = crate::shell::root::test_support::root_window_with(cx, |paths| {
            let mut old = SessionManager::load(paths.legacy_sessions_file());
            old.create_session(SessionProfile::new("s1".into(), "web".into(), chrono::Local::now().naive_local())).unwrap();
        });
        cx.executor().allow_parking();
        let view = nexus(&root, cx);
        assert!(!root.read_with(cx, |r, _| r.workspace().sessions().lock().unwrap().uses_folder()));
        view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).expect("a local shell opens");
        cx.run_until_parked();
        right_click_first_tab(cx);
        let labels = crate::widgets::menu::top_menu_labels(&root, cx);
        assert!(labels.contains(&"Close Tab".to_string()), "{labels:?}");
        assert!(!labels.contains(&"Add to group…".to_string()), "{labels:?}");
        view.update(cx, |v, cx| v.close_all(cx));
    }

    // ---- the sidebar's choice (session groups design §5.1) ----

    fn local(ws: &Workspace, id: &str) -> String {
        let mut p = nexus_core::sessions::model::SessionProfile::new(id.into(), id.into(), chrono::Local::now().naive_local());
        p.protocol = nexus_core::sessions::model::SessionProtocol::Local;
        ws.sessions().lock().unwrap().create_session(p).unwrap().id
    }

    fn make_group(ws: &Workspace, name: &str, members: &[&str]) -> String {
        let sessions = members.iter().map(|s| s.to_string()).collect();
        ws.apply_group_ops(&[nexus_core::groups::GroupOp::Create { name: name.into(), sessions }]).unwrap()[0].clone()
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.refresh().unwrap();
        cx.update(|_, _| {});
        cx.run_until_parked();
    }

    /// Tabs `a1, b1, a2` (left) and group A = {a1, a2}.
    fn grouped(cx: &mut TestAppContext) -> (Entity<Root>, Entity<NexusView>, Workspace, String, &mut VisualTestContext) {
        let (root, cx) = root_window(cx);
        let view = nexus(&root, cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        for id in ["a1", "b1", "a2"] {
            local(&ws, id);
            view.update(cx, |v, cx| v.open_profile(id, cx)).expect("the tab opens");
            cx.run_until_parked();
        }
        let a = make_group(&ws, "A", &["a1", "a2"]);
        draw(cx);
        (root, view, ws, a, cx)
    }

    fn picked(view: &Entity<NexusView>, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |v, _| {
            let (l, r, g) = v.tab_sets();
            let sets = nexus_core::broadcast::TabSets { left: &l, right: &r, grouped: &g };
            let all = v.strip_tabs();
            v.selection.selected(&sets).into_iter().map(|s| all.iter().find(|t| t.session == s).unwrap().profile_id.clone()).collect()
        })
    }

    #[gpui::test]
    fn picking_a_group_shows_its_tabs_and_targets_it(cx: &mut TestAppContext) {
        let (_root, view, _ws, a, cx) = grouped(cx);
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(a.clone()), cx));
        draw(cx);
        assert!(cx.debug_bounds("nexus-tab-0").is_some());
        assert!(cx.debug_bounds("nexus-tab-1").is_none(), "b1 is hidden");
        assert!(cx.debug_bounds("nexus-tab-2").is_some());
        assert_eq!(view.read_with(cx, |v, _| v.selection.target()), BroadcastTarget::Groups);
        assert_eq!(picked(&view, cx), ["a1", "a2"]);
        view.update(cx, |v, cx| v.set_filter(TabFilter::All, cx));
        draw(cx);
        assert!(cx.debug_bounds("nexus-tab-1").is_some());
        assert_eq!(view.read_with(cx, |v, _| v.selection.target()), BroadcastTarget::All);
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn picking_a_group_shows_a_member_in_each_pane(cx: &mut TestAppContext) {
        let (_root, view, _ws, a, cx) = grouped(cx);
        view.update(cx, |v, _| v.tabs.select(Pane::Left, 1));
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(a), cx));
        draw(cx);
        let shown = view.read_with(cx, |v, _| v.tabs().shown_tab(Pane::Left).map(|t| t.profile_id.clone()));
        assert_eq!(shown.as_deref(), Some("a1"));
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn opening_a_tab_outside_the_group_shows_every_tab(cx: &mut TestAppContext) {
        let (_root, view, ws, a, cx) = grouped(cx);
        local(&ws, "b2");
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(a), cx));
        draw(cx);
        view.update(cx, |v, cx| v.open_profile("b2", cx)).expect("b2 opens");
        draw(cx);
        assert_eq!(view.read_with(cx, |v, _| v.filter().clone()), TabFilter::All);
        assert_eq!(view.read_with(cx, |v, _| v.selection.target()), BroadcastTarget::Groups, "the target stays");
        assert!(cx.debug_bounds("nexus-tab-3").is_some());
        let front = view.read_with(cx, |v, _| v.tabs().front_tab().map(|t| t.profile_id.clone()));
        assert_eq!(front.as_deref(), Some("b2"), "the new tab is in front and gets the keys");
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn a_group_deleted_elsewhere_leaves_the_target(cx: &mut TestAppContext) {
        let (_root, view, ws, a, cx) = grouped(cx);
        let b = make_group(&ws, "B", &["b1"]);
        view.update(cx, |v, _| {
            v.selection.toggle_group(&a);
            v.selection.toggle_group(&b);
        });
        ws.apply_group_ops(&[nexus_core::groups::GroupOp::Delete { id: b }]).unwrap();
        draw(cx);
        assert_eq!(view.read_with(cx, |v, _| v.selection.groups().iter().cloned().collect::<Vec<_>>()), std::slice::from_ref(&a));
        let file = ws.groups().lock().unwrap().folder().join(nexus_core::groups::GROUPS_FILE);
        std::fs::write(&file, "{ not json").unwrap();
        ws.groups().lock().unwrap().reload();
        draw(cx);
        assert_eq!(view.read_with(cx, |v, _| v.selection.groups().len()), 1, "an unreadable file keeps the ticks");
        assert!(view.read_with(cx, |v, _| v.command_targets()).is_empty());
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn deleting_the_picked_group_shows_every_tab(cx: &mut TestAppContext) {
        let (_root, view, ws, a, cx) = grouped(cx);
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(a.clone()), cx));
        ws.apply_group_ops(&[nexus_core::groups::GroupOp::Delete { id: a }]).unwrap();
        draw(cx);
        assert_eq!(view.read_with(cx, |v, _| v.filter().clone()), TabFilter::All);
        assert!(cx.debug_bounds("nexus-tab-1").is_some());
        assert_eq!(view.read_with(cx, |v, _| v.selection.target()), BroadcastTarget::Custom);
        assert!(picked(&view, cx).is_empty(), "None, not All");
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn an_empty_filter_leaves_ctrl_w_and_the_active_tab_alone(cx: &mut TestAppContext) {
        let (_root, view, ws, _a, cx) = grouped(cx);
        let c = make_group(&ws, "C", &[]);
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(c), cx));
        draw(cx);
        assert_eq!(view.read_with(cx, |v, _| v.front_session()), None, "no tab in front");
        view.update(cx, |v, cx| v.close_active(cx));
        assert_eq!(view.read_with(cx, |v, _| v.strip_tabs().len()), 3, "Ctrl+W closes nothing hidden");
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn close_other_tabs_keeps_hidden_ones(cx: &mut TestAppContext) {
        let (_root, view, _ws, a, cx) = grouped(cx);
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(a), cx));
        draw(cx);
        let first = view.read_with(cx, |v, _| v.tabs().left()[0].session);
        view.update(cx, |v, cx| v.close_others(first, cx));
        let left: Vec<String> = view.read_with(cx, |v, _| v.strip_tabs().into_iter().map(|t| t.profile_id).collect());
        assert_eq!(left, ["a1", "b1"]);
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn emptying_lainnya_shows_every_tab_and_sends_nowhere(cx: &mut TestAppContext) {
        let (_root, view, _ws, _a, cx) = grouped(cx);
        view.update(cx, |v, cx| v.set_filter(TabFilter::Others, cx));
        draw(cx);
        let b1 = view.read_with(cx, |v, _| v.tabs().left()[1].session);
        view.update(cx, |v, cx| v.close_tab(b1, cx));
        draw(cx);
        assert_eq!(view.read_with(cx, |v, _| v.filter().clone()), TabFilter::All);
        assert!(picked(&view, cx).is_empty(), "None, not every tab");
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn closing_every_tab_keeps_a_group_target(cx: &mut TestAppContext) {
        let (_root, view, _ws, a, cx) = grouped(cx);
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(a), cx));
        view.update(cx, |v, cx| v.close_all(cx));
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.selection.target()), BroadcastTarget::Groups);
    }

    #[gpui::test]
    fn an_empty_group_shows_the_hint(cx: &mut TestAppContext) {
        let (_root, view, ws, _a, cx) = grouped(cx);
        let c = make_group(&ws, "C", &[]);
        view.update(cx, |v, cx| v.set_filter(TabFilter::Group(c), cx));
        draw(cx);
        assert!(cx.debug_bounds("nexus-empty-filter").is_some());
        assert!(cx.debug_bounds("nexus-tab-0").is_none());
        view.update(cx, |v, cx| v.close_all(cx));
    }
}
