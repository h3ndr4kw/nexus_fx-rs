//! The root view: title bar, sidebar, the body card with the pages, startup
//! banners and toasts (`main_screen.dart` `build`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    AnyView, AppContext, FocusHandle, Focusable, KeyDownEvent, ClickEvent, Context, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Task, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::input::{IndentInline, OutdentInline};
use nexus_core::known_hosts::HostKeyDecision;
use nexus_core::paths::FirstRunImport;
use nexus_core::settings::{AppTheme, SettingsStore};
use nexus_core::terminal::input::Mods;
use nexus_core::workspace::{SessionId, Workspace};

use crate::groups::search::GroupList;
use crate::nexus::view::{NexusEvent, NexusView};
use crate::host_key::{self, HostKeyQueue, PromptEvent, PromptReceiver, QueueStep};
use crate::palette::items::{PaletteEntry, palette_entries};
use crate::palette::view::CommandPalette;
use crate::sessions::dialog::SessionsDialog;
use crate::settings::page::{SettingsEvent, SettingsPage};
use crate::explorer::page::ExplorerPage;
use crate::agents::sounds::{AgentSounds, system_player};
use crate::shell::notify::{TransferNotifier, system_toaster};
use crate::shell::shortcuts_dialog::ShortcutsDialog;
use crate::shell::transfer_bar::TransferBar;
use crate::shell::resize_handle::{BAR_DELAY, DOTS_IDLE, DotsState, HandleState, PANEL_GAP, render_resize_handle};
use crate::shell::sidebar::{self, render_sidebar};
use crate::shell::title_bar::{TitleBarState, mode_labels_shown, render_title_bar};
use crate::shell::toast::{Toast, ToastKind, ToastQueue, render_toast};
use crate::shortcuts::{GlobalAction, RouteContext, route_global, step_sidebar_width};
use crate::theme::{InterfaceFont, Theme};
use crate::theme::palette::Rgba8;
use crate::assets::IconName;
use crate::widgets::app_dialog::{ConfirmSpec, app_confirm};
use crate::widgets::dialog::{Backdrop, ModalOptions, ModalStack};
use crate::widgets::key_focus::advance;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Nexus,
    FileExplorer,
    Settings,
}

/// The current page, and the page Settings returns to (`_toggleSettings`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nav {
    pub page: Page,
    previous: Page,
}

impl Default for Nav {
    fn default() -> Self {
        Nav { page: Page::Nexus, previous: Page::Nexus }
    }
}

impl Nav {
    pub fn select(&mut self, page: Page) {
        self.page = page;
        self.previous = page;
    }

    pub fn toggle_settings(&mut self) {
        if self.page == Page::Settings {
            self.page = self.previous;
        } else {
            self.previous = self.page;
            self.page = Page::Settings;
        }
    }
}

/// A problem found at startup, shown above the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub text: SharedString,
    /// Offers Retry (the failed first-run import).
    pub retry: bool,
}

/// Banners for a failed first-run import and for each store that could not
/// be read (`(file, load_error)`).
pub fn startup_banners(import: &FirstRunImport, load_errors: &[(PathBuf, Option<String>)]) -> Vec<Banner> {
    let mut banners = Vec::new();
    if let FirstRunImport::Failed(reason) = import {
        banners.push(Banner {
            text: format!("Could not import the data from NexusFX (Dart): {reason}").into(),
            retry: true,
        });
    }
    for (file, error) in load_errors {
        if let Some(error) = error {
            banners.push(Banner {
                text: format!("Could not read {}: {error}. Changes to it are not saved.", file.display()).into(),
                retry: false,
            });
        }
    }
    banners
}

/// How long the exit waits for the session logs (Dart `_quitNow`).
pub const EXIT_FLUSH_LIMIT: Duration = Duration::from_secs(1);

/// What the process does once its window is gone: every session is closed
/// and its log flushed, for at most [`EXIT_FLUSH_LIMIT`]. What still runs
/// after that ends with the process, as the OS reclaims it anyway.
pub fn flush_for_exit(workspace: &Workspace) {
    workspace.runtime().block_on(workspace.close_all_and_flush_within(EXIT_FLUSH_LIMIT));
}

/// `_offerSessionMigration`: the question before the sessions of the old
/// single file are moved into one `.nxsh` file each in `folder`.
pub fn migration_question(count: usize, folder: &str) -> ConfirmSpec {
    let sessions = if count == 1 { "session" } else { "sessions" };
    ConfirmSpec::new("Move sessions to files?", format!("Move {count} {sessions} to one file each in {folder}?"))
        .detail(
            "The old sessions.json is kept as sessions.json.migrated. If this folder is synced from another PC, wait for the sync to finish first.",
        )
        .confirm_label("Move")
        .cancel_label("Not now")
}

/// The notice after a move that failed, with `showAppConfirm`'s own buttons.
pub fn migration_failed(reason: String) -> ConfirmSpec {
    ConfirmSpec::new("Sessions were not moved", reason).detail("The old sessions.json is still in use.")
}

pub struct Root {
    workspace: Workspace,
    title: SharedString,
    nav: Nav,
    sidebar_visible: bool,
    sidebar_width: f32,
    /// The window's key focus when nothing else holds it; global shortcuts
    /// are caught on its element.
    focus: FocusHandle,
    /// Focus of the sidebar card (`_sidebarFocusNode`) and the item the
    /// keyboard is on (`_sidebarIndex`).
    sidebar_focus: FocusHandle,
    /// Around the modal on top: Tab stays inside it.
    modal_focus: FocusHandle,
    sidebar_index: usize,
    /// Alt+S asked for sidebar focus; applied on the next render, once the
    /// sidebar is on screen.
    sidebar_focus_pending: bool,
    /// Pointer x and width when the sash drag started.
    sash_drag: Option<(f32, f32)>,
    /// When the pointer came to rest on the resize handle.
    handle_hovered_since: Option<Instant>,
    /// Redraws once the handle's accent bar is due; replacing it cancels it.
    handle_bar_timer: Option<Task<()>>,
    /// The grip dots of the resize handle.
    dots: DotsState,
    /// Hides the dots after `DOTS_IDLE`; replacing it cancels it.
    dots_timer: Option<Task<()>>,
    /// Newest sidebar width waiting to be written (see `save_sidebar_width`).
    pending_width: Arc<Mutex<Option<f64>>>,
    banners: Vec<Banner>,
    retrying: bool,
    toasts: ToastQueue,
    modals: ModalStack,
    host_keys: HostKeyQueue,
    /// The open host-key dialog, closed by request (never by session).
    host_key_view: Option<AnyView>,
    nexus_page: Entity<NexusView>,
    _nexus_events: gpui::Subscription,
    file_explorer_page: Entity<ExplorerPage>,
    transfer_bar: Entity<TransferBar>,
    /// Tells of transfers while the window is in the background; it lives as long as the window.
    _transfer_notifier: Entity<TransferNotifier>,
    _agent_sounds: Entity<AgentSounds>,
    settings_page: Entity<SettingsPage>,
    _settings_events: gpui::Subscription,
    /// Ids of the sidebar groups shown folded (`OTHERS_ID` for `Other`);
    /// kept while the app runs, never saved.
    group_collapsed: HashSet<String>,
    /// The list of groups: its scrolling and the search over it.
    pub(crate) group_list: GroupList,
    /// How far the Agents panel is scrolled.
    pub(crate) agents_scroll: ScrollHandle,
}

impl Root {
    pub fn new(workspace: Workspace, title: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved_width = {
            let settings = workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            settings.get().left_sidebar_width
        };
        let banners = Self::current_banners(&workspace);
        let nexus_page = cx.new(|cx| NexusView::new(workspace.clone(), cx));
        let nexus_events = cx.subscribe(&nexus_page, |root, _, event: &NexusEvent, cx| match event {
            NexusEvent::Toast(text, kind, duration) => root.show_toast(text.clone(), *kind, *duration, cx),
        });
        let settings_page = cx.new(|cx| SettingsPage::new(workspace.clone(), window, cx));
        let settings_events = cx.subscribe(&settings_page, |root, _, event: &SettingsEvent, cx| match event {
            SettingsEvent::Toast(text, kind, duration) => root.show_toast(text.clone(), *kind, *duration, cx),
            // The page wrote it already.
            SettingsEvent::AppTheme(theme) => root.show_app_theme(*theme, cx),
            // The banners tell what the storage could not read.
            SettingsEvent::SessionsReopened => {
                root.banners = Self::current_banners(&root.workspace);
                cx.notify();
            }
        });
        let focus = cx.focus_handle();
        let file_explorer_page = {
            let (workspace, focus) = (workspace.clone(), focus.clone());
            cx.new(|cx| ExplorerPage::new(workspace, focus, window, cx))
        };
        let transfer_bar = {
            let workspace = workspace.clone();
            cx.new(|cx| TransferBar::new(workspace, cx))
        };
        let transfer_notifier = {
            let workspace = workspace.clone();
            cx.new(|cx| TransferNotifier::new(workspace, system_toaster(), window, cx))
        };
        let agent_sounds = {
            let workspace = workspace.clone();
            cx.new(|cx| AgentSounds::new(workspace, system_player(), cx))
        };
        // Alt+F4 and the system menu ask like the close button does.
        window.on_window_should_close(cx, |window, cx| {
            let Some(Some(root)) = window.root::<Root>() else { return true };
            if !root.read(cx).workspace.has_active_transfers() && !root.read(cx).archive_running(cx) {
                return true;
            }
            window.defer(cx, move |window, cx| root.update(cx, |root, cx| root.request_close(window, cx)));
            false
        });
        Root {
            title,
            nav: Nav::default(),
            // `MainScreen.initialSidebarVisible` defaults to false.
            sidebar_visible: false,
            sidebar_width: sidebar::initial_width(saved_width),
            group_collapsed: HashSet::new(),
            group_list: GroupList::default(),
            agents_scroll: ScrollHandle::new(),
            focus,
            sidebar_focus: cx.focus_handle(),
            modal_focus: cx.focus_handle(),
            sidebar_index: 0,
            sidebar_focus_pending: false,
            sash_drag: None,
            handle_hovered_since: None,
            handle_bar_timer: None,
            dots: DotsState::default(),
            dots_timer: None,
            pending_width: Arc::default(),
            banners,
            retrying: false,
            toasts: ToastQueue::default(),
            modals: ModalStack::default(),
            host_keys: HostKeyQueue::default(),
            host_key_view: None,
            nexus_page,
            _nexus_events: nexus_events,
            file_explorer_page,
            transfer_bar,
            _transfer_notifier: transfer_notifier,
            _agent_sounds: agent_sounds,
            settings_page,
            _settings_events: settings_events,
            workspace,
        }
    }

    fn current_banners(workspace: &Workspace) -> Vec<Banner> {
        let paths = workspace.paths();
        let settings = workspace.settings();
        let sessions = workspace.sessions();
        let known_hosts = workspace.known_hosts();
        let (sessions_at, sessions_error) = {
            let m = sessions.lock().unwrap_or_else(|e| e.into_inner());
            let at = if m.uses_folder() { m.storage_folder().to_path_buf() } else { paths.legacy_sessions_file() };
            (at, m.load_error().map(str::to_owned))
        };
        let errors = [
            (paths.settings_file(), settings.lock().unwrap_or_else(|e| e.into_inner()).load_error().map(str::to_owned)),
            (sessions_at, sessions_error),
            (
                paths.known_hosts_file(),
                known_hosts.lock().unwrap_or_else(|e| e.into_inner()).load_error().map(str::to_owned),
            ),
        ];
        startup_banners(&workspace.first_run_import(), &errors)
    }

    /// Called once after the window opens (`main_screen.dart`'s post-frame
    /// callback): asks to move the sessions of the old single file into
    /// files when there are any, then opens the Sessions dialog when
    /// `show_session_dialog_at_startup` is on.
    pub fn on_startup(&mut self, show_sessions_dialog: bool, window: &mut Window, cx: &mut Context<Self>) {
        let question = {
            let sessions = self.workspace.sessions();
            let m = sessions.lock().unwrap_or_else(|e| e.into_inner());
            m.pending_migration().map(|count| migration_question(count, &m.storage_folder().display().to_string()))
        };
        let Some(question) = question else {
            if show_sessions_dialog {
                self.open_sessions_dialog(window, cx);
            }
            return;
        };
        let this = cx.entity().downgrade();
        // Dialogs open through the root, which is being updated right now.
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, question, move |do_move, window, cx| {
                let _ = this.update(cx, |root, cx| root.answer_migration(do_move, show_sessions_dialog, window, cx));
            });
        });
    }

    /// The answer to the move question. A move that failed is explained
    /// first; the Sessions dialog follows either way when it is wanted.
    fn answer_migration(&mut self, do_move: bool, show_sessions_dialog: bool, window: &mut Window, cx: &mut Context<Self>) {
        let problem = if do_move {
            let sessions = self.workspace.sessions();
            let moved = sessions.lock().unwrap_or_else(|e| e.into_inner()).migrate_to_folder();
            moved.err()
        } else {
            None
        };
        cx.notify();
        let Some(reason) = problem else {
            if show_sessions_dialog {
                self.open_sessions_dialog(window, cx);
            }
            return;
        };
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, migration_failed(reason), move |_, window, cx| {
                if show_sessions_dialog {
                    let _ = this.update(cx, |root, cx| root.open_sessions_dialog(window, cx));
                }
            });
        });
    }

    /// `_openStartupSessionsDialog`: the title-bar button, Alt+1, the
    /// palette's Open Sessions Manager and startup.
    pub fn open_sessions_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        SessionsDialog::open(self, window, cx);
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub fn nexus(&self) -> &Entity<NexusView> {
        &self.nexus_page
    }

    /// `connectSessionInTerminal`: show the Nexus page and open the session
    /// as a tab in the left pane.
    pub fn connect_profile(&mut self, profile_id: &str, cx: &mut Context<Self>) -> Option<SessionId> {
        self.select_page(Page::Nexus, cx);
        self.nexus_page.update(cx, |nexus, cx| nexus.open_profile(profile_id, cx))
    }

    /// `_openSessionInFileExplorer`: a new File Explorer tab with this
    /// session's node on the right. A local session has none.
    pub fn open_in_explorer(&mut self, profile_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(node) = self.workspace.node_for_session(profile_id) else { return };
        self.select_page(Page::FileExplorer, cx);
        self.file_explorer_page.update(cx, |page, cx| page.add_tab(node, window, cx));
    }

    /// Where the modal stack is about to put the focus (see
    /// `ModalStack::queued_focus`).
    pub fn queued_modal_focus(&self) -> Option<FocusHandle> {
        self.modals.queued_focus()
    }

    /// Opens a dialog (or, with `clear`, a menu without the dimmed barrier)
    /// above the body and focuses `focus`.
    pub fn push_modal(&mut self, view: AnyView, focus: FocusHandle, options: ModalOptions, cx: &mut Context<Self>) {
        self.modals.push_with(view, focus, options);
        cx.notify();
    }

    #[cfg(test)]
    pub fn modal_count(&self) -> usize {
        self.modals.len()
    }

    /// Shows the host-key prompts `UiPrompter` sends, one dialog at a time.
    /// Prompts sent before this call wait in the channel.
    pub fn attach_host_key_prompts(&mut self, mut prompts: PromptReceiver, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Some(event) = prompts.recv().await {
                if this.update(cx, |root, cx| root.on_prompt_event(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_prompt_event(&mut self, event: PromptEvent, cx: &mut Context<Self>) {
        let step = match event {
            PromptEvent::Ask(prompt, reply) => self.host_keys.ask(prompt, reply),
            PromptEvent::Cancel(request) => self.host_keys.cancel(request),
        };
        self.apply_host_key_step(step, cx);
    }

    /// A button (or Escape / Enter) in the host-key dialog for `request`.
    pub fn answer_host_key(&mut self, request: u64, decision: HostKeyDecision, cx: &mut Context<Self>) {
        let step = self.host_keys.answer(request, decision);
        self.apply_host_key_step(step, cx);
    }

    fn apply_host_key_step(&mut self, step: QueueStep, cx: &mut Context<Self>) {
        if step.close
            && let Some(view) = self.host_key_view.take()
        {
            self.modals.remove(&view, self.focus.clone());
        }
        if let Some(prompt) = step.show {
            let (view, focus) = host_key::new_dialog(prompt, cx);
            self.host_key_view = Some(view.clone());
            self.modals.push_with(view, focus, ModalOptions { dismiss_on_barrier: false, ..Default::default() });
        }
        cx.notify();
    }

    /// Closes `view` if it is open, wherever it is in the stack.
    pub fn remove_modal(&mut self, view: &AnyView, cx: &mut Context<Self>) {
        self.modals.remove(view, self.focus.clone());
        // A dialog may have written the settings (the Sessions dialog's
        // startup box): the page under it shows the file again.
        self.page_shown(cx);
        cx.notify();
    }

    /// Escape or a click on the barrier: closes the top modal and tells it.
    fn dismiss_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on_dismiss = self.modals.top().and_then(|(_, options)| options.on_dismiss.clone());
        let open = self.modals.len();
        self.pop_modal(cx);
        if self.modals.len() < open && let Some(on_dismiss) = on_dismiss {
            // After this update: the callback may open another dialog.
            window.defer(cx, move |window, cx| on_dismiss(window, cx));
        }
    }

    pub fn pop_modal(&mut self, cx: &mut Context<Self>) {
        // Closing the host-key dialog any other way still answers it.
        let top_is_host_key = matches!((self.modals.top(), &self.host_key_view), (Some((top, _)), Some(v)) if top.entity_id() == v.entity_id());
        if top_is_host_key && let Some(request) = self.host_keys.open_request() {
            self.answer_host_key(request, HostKeyDecision::Reject, cx);
            return;
        }
        self.modals.pop();
        self.page_shown(cx);
        cx.notify();
    }

    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.nav.toggle_settings();
        self.page_shown(cx);
        cx.notify();
    }

    /// The Settings page shows what the settings file holds, and other
    /// parts of the app write that file too: it reads it again each time
    /// it comes up.
    fn page_shown(&mut self, cx: &mut Context<Self>) {
        if self.nav.page == Page::Settings {
            self.settings_page.update(cx, |page, cx| page.shown(cx));
        }
        if self.nav.page == Page::FileExplorer {
            self.file_explorer_page.update(cx, |page, cx| page.shown(cx));
        }
    }

    #[cfg(test)]
    pub(crate) fn banner_texts(&self) -> Vec<String> {
        self.banners.iter().map(|b| b.text.to_string()).collect()
    }

    #[cfg(test)]
    pub(crate) fn settings_page(&self) -> &Entity<SettingsPage> {
        &self.settings_page
    }

    #[cfg(test)]
    pub(crate) fn file_explorer_page(&self) -> &Entity<ExplorerPage> {
        &self.file_explorer_page
    }

    #[cfg(test)]
    pub(crate) fn shown_page(&self) -> Page {
        self.nav.page
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_visible = !self.sidebar_visible;
        if !self.sidebar_visible {
            self.forget_handle();
        }
        cx.notify();
    }

    /// The sidebar went away and its handle with it: nothing is hovered or
    /// dragged, and there are no dots to hide later (Dart `_detach`).
    fn forget_handle(&mut self) {
        self.sash_drag = None;
        self.handle_hovered_since = None;
        self.handle_bar_timer = None;
        self.dots.reset();
        self.dots_timer = None;
    }

    /// The title bar's button and Ctrl+Shift+B.
    pub(crate) fn toggle_runbook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.nexus_page.update(cx, |n, cx| n.toggle_runbook(window, cx));
        cx.notify();
    }

    pub(crate) fn group_collapsed(&self, id: &str) -> bool {
        self.group_collapsed.contains(id)
    }

    pub(crate) fn unfold_group(&mut self, id: &str, cx: &mut Context<Self>) {
        self.group_collapsed.remove(id);
        cx.notify();
    }

    /// Folds or unfolds a sidebar group.
    pub(crate) fn toggle_group(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.group_collapsed.remove(id) {
            self.group_collapsed.insert(id.to_string());
        }
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_sidebar_width(&mut self, width: f32, cx: &mut Context<Self>) {
        self.sidebar_width = width;
        cx.notify();
    }

    pub fn select_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.nav.select(page);
        self.page_shown(cx);
        cx.notify();
    }

    /// No group is picked any more: the strip shows every tab, and the
    /// broadcast goes to all (groups design §5.1).
    pub(crate) fn show_every_tab(&mut self, cx: &mut Context<Self>) {
        self.nexus_page.update(cx, |view, cx| view.set_filter(crate::groups::model::TabFilter::All, cx));
    }

    /// Whether a menu is open above everything else.
    pub(crate) fn menu_open(&self) -> bool {
        self.modals.top().is_some_and(|(view, _)| crate::widgets::menu::is_menu(view))
    }

    /// The window's key focus holder: global shortcuts are caught on its
    /// element, so the window gives it focus when it opens.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The sidebar items in order (`_sidebarTabs`).
    const SIDEBAR_PAGES: [Page; 1] = [Page::Nexus];

    /// The sidebar is drawn: shown, and not on the File Explorer page (which
    /// has none; the choice comes back with the other pages).
    fn sidebar_drawn(&self) -> bool {
        self.sidebar_visible && self.nav.page != Page::FileExplorer
    }

    /// Runs a global shortcut (`_handleKeyEvent`).
    fn run_global(&mut self, action: GlobalAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            GlobalAction::ToggleSidebar => {
                if self.sidebar_visible && self.sidebar_focus.is_focused(window) {
                    window.focus(&self.focus, cx);
                }
                self.toggle_sidebar(cx);
            }
            GlobalAction::OpenSessionsManager => self.open_sessions_dialog(window, cx),
            GlobalAction::QuickConnect => self.open_command_palette(true, window, cx),
            GlobalAction::CommandPalette => self.open_command_palette(false, window, cx),
            GlobalAction::ShowPage(page) => self.select_page(page, cx),
            GlobalAction::ToggleCommandPane => self.nexus_page.update(cx, |n, cx| n.toggle_command_pane(window, cx)),
            GlobalAction::ToggleSettings => self.toggle_settings(cx),
            GlobalAction::FocusSidebar => {
                self.sidebar_visible = true;
                // The page open now; Settings is not a sidebar item (index 0).
                self.sidebar_index = Self::SIDEBAR_PAGES.iter().position(|p| *p == self.nav.page).unwrap_or(0);
                self.sidebar_focus_pending = true;
                cx.notify();
            }
            GlobalAction::ShrinkSidebar | GlobalAction::GrowSidebar => {
                self.sidebar_visible = true;
                self.sidebar_width = step_sidebar_width(self.sidebar_width, action == GlobalAction::GrowSidebar);
                self.save_sidebar_width(cx);
                cx.notify();
            }
            GlobalAction::ToggleFullscreen => {
                // F11 takes the window out from under a session fullscreen.
                self.nexus_page.update(cx, |n, cx| n.forget_fullscreen(cx));
                window.toggle_fullscreen();
            }
            GlobalAction::ShowShortcuts => {
                // The modal stack updates this view: after this update.
                window.defer(cx, |window, cx| {
                    ShortcutsDialog::open(window, cx);
                });
            }
            GlobalAction::Quit => self.confirm_quit(window, cx),
            GlobalAction::SidebarUp | GlobalAction::SidebarDown => {
                let n = Self::SIDEBAR_PAGES.len();
                self.sidebar_index =
                    if action == GlobalAction::SidebarDown { (self.sidebar_index + 1) % n } else { (self.sidebar_index + n - 1) % n };
                // Moving opens the page at once; focus stays in the sidebar.
                self.select_page(Self::SIDEBAR_PAGES[self.sidebar_index], cx);
            }
            GlobalAction::SidebarActivate => {
                self.select_page(Self::SIDEBAR_PAGES[self.sidebar_index], cx);
                window.focus(&self.focus, cx);
            }
            GlobalAction::SidebarBlur => {
                window.focus(&self.focus, cx);
                cx.notify();
            }
            GlobalAction::NextTab => self.nexus_page.update(cx, |n, cx| n.next_tab(cx)),
            GlobalAction::PrevTab => self.nexus_page.update(cx, |n, cx| n.prev_tab(cx)),
            GlobalAction::CloseTab => self.nexus_page.update(cx, |n, cx| n.close_active(cx)),
            GlobalAction::SelectTab(i) => self.nexus_page.update(cx, |n, cx| n.select_number(i, cx)),
            GlobalAction::FocusTerminal => self.nexus_page.update(cx, |n, cx| n.focus_active(window, cx)),
            GlobalAction::ToggleRunbook => self.toggle_runbook(window, cx),
            GlobalAction::ToggleSessionFullscreen => {
                self.nexus_page.update(cx, |n, cx| n.toggle_session_fullscreen(None, window, cx))
            }
            GlobalAction::FocusRunbook => self.nexus_page.update(cx, |n, cx| n.focus_runbook(window, cx)),
            GlobalAction::GrowRunbook => self.nexus_page.update(cx, |n, cx| n.step_runbook_width(true, window, cx)),
            GlobalAction::ShrinkRunbook => self.nexus_page.update(cx, |n, cx| n.step_runbook_width(false, window, cx)),
            GlobalAction::ResetRunbook => self.nexus_page.update(cx, |n, cx| n.reset_runbook_width(cx)),
        }
    }

    /// Whether a compress or extract is under way, in the workspace or on
    /// the File Explorer's page.
    pub(crate) fn archive_running(&self, cx: &gpui::App) -> bool {
        self.workspace.archive_jobs() > 0 || self.file_explorer_page.read(cx).archive_running()
    }

    /// Ctrl+Q (`_confirmAndExit`): exit after a confirmation.
    fn confirm_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = format!("Exit {}?", self.title);
        let active = self.workspace.transfers().iter().filter(|job| job.is_active()).count();
        let mut note = if active > 0 { format!(" {active} file transfer(s) still running will be cancelled.") } else { String::new() };
        if self.archive_running(cx) {
            note.push_str(" A compress or extract still running will be stopped.");
        }
        let body = format!(
            "Are you sure you want to exit {}? Any running terminal sessions will be terminated.{note}",
            self.title
        );
        let spec = ConfirmSpec::new(title, body).confirm_label("Exit").danger().icon(IconName::Logout);
        // Dialogs open through the root, which is being updated right now.
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, spec, move |exit, window, _| {
                // `_quitNow`: the window goes at once, as with the title
                // bar's close button. The app ends with its last window and
                // `flush_for_exit` then gives the session logs a moment.
                // Dart's `ClipboardTempStore.cleanup()` has no Rust store to
                // clean.
                if exit {
                    workspace.cancel_all_transfers();
                    window.remove_window();
                }
            });
        });
    }

    /// The close button and Alt+F4 (`onWindowClose`): the window goes at
    /// once, unless file transfers are running; then it asks first.
    pub(crate) fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.workspace.transfers().iter().filter(|job| job.is_active()).count();
        let archive = self.archive_running(cx);
        if active == 0 && !archive {
            window.remove_window();
            return;
        }
        let spec = if active == 0 {
            ConfirmSpec::new("Archive still running", "A compress or extract is still running. Quitting stops it and may leave a partial file.")
                .confirm_label("Quit anyway")
        } else {
            let also = if archive { " A compress or extract is also still running." } else { "" };
            ConfirmSpec::new(
                "File transfers still running",
                format!(
                    "{active} file transfer(s) are still running. Quitting cancels them and may leave incomplete files at the destination.{also}"
                ),
            )
            .confirm_label("Cancel transfers & quit")
        }
        .cancel_label("Keep running")
        .danger();
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, spec, move |quit, window, _| {
                if quit {
                    workspace.cancel_all_transfers();
                    window.remove_window();
                }
            });
        });
    }

    /// Ctrl+Shift+P: the full command palette; Ctrl+Space (`sessions_only`):
    /// quick connect.
    fn open_command_palette(&mut self, sessions_only: bool, window: &mut Window, cx: &mut Context<Self>) {
        let entries = {
            let (groups, sessions) = (self.workspace.groups(), self.workspace.sessions());
            let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
            let sessions = sessions.lock().unwrap_or_else(|e| e.into_inner());
            palette_entries(&sessions, &groups.groups(), sessions_only)
        };
        window.defer(cx, move |window, cx| {
            // Several picked sessions open one after the other, in list order.
            CommandPalette::open(window, cx, entries, |chosen, window, cx| {
                if let Some(Some(root)) = window.root::<Root>() {
                    root.update(cx, |root, cx| {
                        for entry in chosen {
                            root.run_palette_entry(entry, window, cx);
                        }
                    });
                }
            });
        });
    }

    pub(crate) fn run_palette_entry(&mut self, entry: PaletteEntry, window: &mut Window, cx: &mut Context<Self>) {
        match entry {
            PaletteEntry::SetTheme(theme) => self.set_app_theme(theme, cx),
            PaletteEntry::Session { id, .. } => {
                self.connect_profile(&id, cx);
            }
            PaletteEntry::ShowKeyboardShortcuts => {
                // The modal stack updates this view: after this update.
                window.defer(cx, |window, cx| {
                    ShortcutsDialog::open(window, cx);
                });
            }
            PaletteEntry::OpenSessionsManager => self.open_sessions_dialog(window, cx),
            PaletteEntry::ToggleSplitView => {
                self.select_page(Page::Nexus, cx);
                self.nexus_page.update(cx, |n, cx| n.toggle_split(cx));
            }
        }
    }

    /// `SettingsService.setAppTheme`: the new theme shows at once and is
    /// saved off the UI thread.
    fn set_app_theme(&mut self, theme: AppTheme, cx: &mut Context<Self>) {
        self.show_app_theme(theme, cx);
        let store = self.workspace.settings();
        cx.background_executor()
            .spawn(async move {
                // A store that failed to load is read-only; its banner says so.
                let _ = SettingsStore::update_blocking(&store, move |s| s.app_theme = theme);
            })
            .detach();
    }

    /// Makes `theme` the theme of the window, without writing it.
    fn show_app_theme(&mut self, theme: AppTheme, cx: &mut Context<Self>) {
        let terminal_mode = cx.global::<Theme>().terminal_mode;
        cx.set_global(Theme { app: theme, terminal_mode });
        crate::widgets::field::sync_component_theme(cx);
        cx.notify();
    }

    fn on_key_capture(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        let mods = Mods { ctrl: m.control, alt: m.alt, shift: m.shift, meta: m.platform };
        let ctx = RouteContext {
            modal_open: self.modals.is_open(),
            sidebar_focused: self.sidebar_visible && self.sidebar_focus.is_focused(window),
            page: self.nav.page,
            runbook_open: self.nexus_page.read(cx).runbook_visible(),
            runbook_focused: self.nexus_page.read(cx).runbook_focused(window, cx),
        };
        // Fullscreen shows one session: a tab key would swap it unseen.
        let tab_key = matches!(e.keystroke.key.as_str(), "tab" | "t" | "pageup" | "pagedown");
        if ctx.page == Page::Nexus && m.control && tab_key && self.nexus_page.read(cx).is_session_fullscreen() {
            return;
        }
        if let Some(action) = route_global(&e.keystroke.key, mods, ctx) {
            // Held down, it would flip in and out.
            if action != GlobalAction::ToggleSessionFullscreen || !e.is_held {
                self.run_global(action, window, cx);
            }
            cx.stop_propagation();
            return;
        }
        // The File Explorer has no focus of its own: its keys come from
        // here, after the global ones (Dart's `Focus.onKeyEvent` of the
        // view), unless a dialog or the sidebar has the keyboard.
        if ctx.page == Page::FileExplorer
            && !ctx.modal_open
            && !ctx.sidebar_focused
            && self.file_explorer_page.update(cx, |page, cx| page.on_key(e, window, cx))
        {
            cx.stop_propagation();
        }
    }

    /// Tab or Shift+Tab that nothing on screen took for itself: the next
    /// control of the dialog on top, or of the Settings page. `false` where
    /// there is no form (a terminal sends Tab to the shell, the File
    /// Explorer changes panes).
    fn move_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let form = if self.modals.is_open() {
            self.modal_focus.clone()
        } else if self.nav.page == Page::Settings {
            self.settings_page.focus_handle(cx)
        } else {
            return false;
        };
        advance(&form, forward, window, cx);
        true
    }

    fn on_tab_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        if e.keystroke.key == "tab" && !m.control && !m.alt && !m.platform && self.move_focus(!m.shift, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Pointer over or down on the sidebar or the resize handle: the grip
    /// dots show, also after the user worked in the page.
    pub fn on_sidebar_pointer(&mut self, cx: &mut Context<Self>) {
        self.update_dots(cx, DotsState::sidebar_pointer);
    }

    /// Applies a pointer event to the dots and starts the idle timer again
    /// when the event asks for it.
    fn update_dots(&mut self, cx: &mut Context<Self>, event: fn(&mut DotsState) -> bool) {
        if !self.sidebar_visible {
            return;
        }
        let was = self.dots.visible();
        let restart = event(&mut self.dots);
        if self.dots.visible() != was {
            cx.notify();
        }
        if restart {
            self.dots_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(DOTS_IDLE).await;
                let _ = this.update(cx, |this, cx| {
                    let busy = this.sash_drag.is_some() || this.handle_hovered_since.is_some();
                    let was = this.dots.visible();
                    this.dots.idle(busy);
                    if this.dots.visible() != was {
                        cx.notify();
                    }
                });
            }));
        }
    }

    /// The pointer came onto or left the resize handle. The accent bar
    /// follows after `BAR_DELAY`, so the handle is drawn again then.
    pub fn on_handle_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.handle_hovered_since = hovered.then(Instant::now);
        self.handle_bar_timer = hovered.then(|| {
            cx.spawn(async move |this, cx| {
                // A little over the delay: the redraw must find it elapsed.
                cx.background_executor().timer(BAR_DELAY + Duration::from_millis(15)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
        });
        cx.notify();
    }

    pub fn start_sash_drag(&mut self, x: f32, cx: &mut Context<Self>) {
        self.sash_drag = Some((x, self.sidebar_width));
        self.on_sidebar_pointer(cx);
        cx.notify();
    }

    fn on_mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        // `MouseRegion.onHover` around the whole window.
        self.update_dots(cx, DotsState::pointer_moved);
        // The release can be missed (e.g. over the caption drag area): end
        // the drag once the left button is no longer down.
        if self.sash_drag.is_some() && e.pressed_button != Some(MouseButton::Left) {
            self.on_mouse_up(cx);
            return;
        }
        if let Some((start_x, start_width)) = self.sash_drag {
            let width = sidebar::clamp_sidebar_width(start_width + f32::from(e.position.x) - start_x);
            if width != self.sidebar_width {
                self.sidebar_width = width;
                cx.notify();
            }
        }
    }

    fn on_mouse_up(&mut self, cx: &mut Context<Self>) {
        if let Some((_, start_width)) = self.sash_drag.take() {
            // Dart saves on a real drag end only; a plain click changes nothing.
            if self.sidebar_width != start_width {
                self.save_sidebar_width(cx);
            }
            self.on_sidebar_pointer(cx);
        }
    }

    pub fn sash_double_click(&mut self, cx: &mut Context<Self>) {
        self.sash_drag = None;
        self.sidebar_width = sidebar::double_click_width(self.sidebar_width);
        self.save_sidebar_width(cx);
        cx.notify();
    }

    /// Writes `left_sidebar_width` off the UI thread.
    fn save_sidebar_width(&mut self, cx: &mut Context<Self>) {
        // Latest wins: every job takes the newest pending width under one
        // lock, so an older width can never be written after a newer one.
        *self.pending_width.lock().unwrap_or_else(|e| e.into_inner()) = Some(f64::from(self.sidebar_width));
        let store = self.workspace.settings();
        let pending = self.pending_width.clone();
        cx.background_executor()
            .spawn(async move {
                let mut slot = pending.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(width) = slot.take() {
                    // A store that failed to load is read-only; its banner says so.
                    let _ = SettingsStore::update_blocking(&store, move |s| s.left_sidebar_width = width);
                }
            })
            .detach();
    }

    /// Re-reads what the shell shows from settings (after a retried import
    /// reloaded the stores): sidebar width and theme.
    fn reload_from_settings(&mut self, cx: &mut Context<Self>) {
        let (width, app, terminal_mode) = {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            let s = settings.get();
            (s.left_sidebar_width, s.app_theme, s.nexus_terminal_theme_mode)
        };
        self.sidebar_width = sidebar::initial_width(width);
        cx.set_global(Theme { app, terminal_mode });
        crate::widgets::field::sync_component_theme(cx);
    }

    fn select_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        // Working in the page: the dots go until a sidebar is touched.
        let was = self.dots.visible();
        self.dots.select_main();
        self.dots_timer = None;
        if was {
            cx.notify();
        }
    }

    fn retry_import(&mut self, cx: &mut Context<Self>) {
        if self.retrying {
            return;
        }
        self.retrying = true;
        cx.notify();
        let workspace = self.workspace.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx.background_executor().spawn(async move { workspace.retry_first_run_import() }).await;
            let _ = this.update(cx, |this, cx| {
                this.retrying = false;
                this.banners = Self::current_banners(&this.workspace);
                if !matches!(outcome, FirstRunImport::Failed(_)) {
                    this.reload_from_settings(cx);
                }
                match outcome {
                    FirstRunImport::Failed(reason) => this.show_toast(
                        format!("Import failed again: {reason}").into(),
                        ToastKind::Error,
                        Duration::from_secs(4),
                        cx,
                    ),
                    _ => this.show_toast("Import finished".into(), ToastKind::Success, Duration::from_secs(4), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The toast on screen (tests).
    #[cfg(test)]
    pub(crate) fn toast_text(&self) -> Option<SharedString> {
        self.toasts.current().map(|toast| toast.text.clone())
    }

    #[cfg(test)]
    pub(crate) fn toast_kind(&self) -> Option<ToastKind> {
        self.toasts.current().map(|toast| toast.kind)
    }

    /// Shows a floating toast for `duration`; toasts queue one at a time.
    pub fn show_toast(&mut self, text: SharedString, kind: ToastKind, duration: Duration, cx: &mut Context<Self>) {
        if self.toasts.push(Toast { text, kind, duration }) {
            self.schedule_toast_end(duration, cx);
        }
        cx.notify();
    }

    fn schedule_toast_end(&mut self, duration: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(next) = this.toasts.pop().map(|t| t.duration) {
                    this.schedule_toast_end(next, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn render_banners(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = cx.global::<Theme>().palette();
        let retrying = self.retrying;
        div().flex().flex_col().children(self.banners.iter().enumerate().map(|(i, banner)| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .m(px(8.0))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(4.0))
                .bg(p.error.with_alpha(0.15).hsla())
                .border_1()
                .border_color(p.error.with_alpha(0.6).hsla())
                .child(div().flex_1().text_size(px(12.0)).text_color(p.primary_text().hsla()).child(banner.text.clone()))
                .when(banner.retry, |row| {
                    row.child(
                        div()
                            .id(("banner-retry", i))
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .text_size(px(12.0))
                            .bg(p.primary.hsla())
                            .text_color(p.on_primary().hsla())
                            .when(retrying, |b| b.opacity(0.6))
                            .when(!retrying, |b| b.cursor_pointer())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.retry_import(cx)))
                            .child("Retry"),
                    )
                })
        }))
    }
}

impl Root {
    /// The top modal over everything: a barrier (Flutter's `Colors.black54`
    /// for dialogs, clear for menus) that closes it when clicked, and Escape
    /// closes it unless the dialog handled the key itself.
    fn render_modal_layer(
        index: usize,
        view: AnyView,
        form: Option<&FocusHandle>,
        options: &ModalOptions,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id(("modal-layer", index))
            .when_some(form, |d, form| d.track_focus(form))
            .absolute()
            .inset_0()
            .occlude()
            .when(options.backdrop == Backdrop::Dim, |d| d.bg(Rgba8 { r: 0, g: 0, b: 0, a: 0x8A }.hsla()))
            // Cards swallow their own clicks, so only the barrier gets here.
            .when(options.dismiss_on_barrier, |d| {
                d.on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, window, cx| this.dismiss_modal(window, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(|this, _: &MouseDownEvent, window, cx| this.dismiss_modal(window, cx)))
            })
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    this.dismiss_modal(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(view)
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        // `AppTheme.interfaceFont`: everything in the window is drawn in
        // it unless it names a font of its own (terminals, the status bar,
        // monospace fields).
        let interface_font = {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            // `UiZoom`: whoever wrote the setting, the window takes it.
            crate::shell::zoom::apply(settings.get().ui_zoom);
            InterfaceFont::resolve(&settings.get().interface_font, || window.text_system().all_font_names(), cx)
        };
        // A page that is not shown is not drawn, and the focus is not left
        // on what is not drawn: the page would have it back, unasked, the
        // next time it is shown.
        if self.nav.page != Page::Settings && self.settings_page.read(cx).holds_focus(window, cx) {
            window.focus(&self.focus, cx);
        }
        if self.nav.page != Page::FileExplorer && self.file_explorer_page.read(cx).holds_focus(window, cx) {
            window.focus(&self.focus, cx);
        }
        if let Some(focus) = self.modals.take_focus_request() {
            window.focus(&focus, cx);
        } else if self.sidebar_focus_pending && !self.modals.is_open() {
            window.focus(&self.sidebar_focus, cx);
        }
        self.sidebar_focus_pending = false;
        // Another page ends the session fullscreen, which covers the window.
        if self.nav.page != Page::Nexus && self.nexus_page.read(cx).is_session_fullscreen() {
            self.nexus_page.update(cx, |n, cx| n.exit_fullscreen(window, cx));
        }
        let full = self.nexus_page.read(cx).is_session_fullscreen();
        // Room for the groups; the search over them is not left with the
        // keyboard when they are not drawn.
        let wide = self.nav.page == Page::Nexus && !sidebar::is_compact(self.sidebar_width);
        if !(wide && self.sidebar_drawn() && !full) && self.group_list.holds_focus(window, cx) {
            window.focus(&self.focus, cx);
        }
        let title_bar = render_title_bar(
            TitleBarState {
                title: self.title.clone(),
                sidebar_visible: self.sidebar_drawn(),
                maximized: window.is_maximized(),
                fullscreen: window.is_fullscreen(),
                runbook: (self.nav.page == Page::Nexus).then(|| self.nexus_page.read(cx).runbook_visible()),
                page: self.nav.page,
                mode_labels: mode_labels_shown(f32::from(window.viewport_size().width)),
            },
            p,
            cx,
        );
        let page = self.nav.page;
        let page_layer = |view: AnyView, shown: bool| div().absolute().inset_0().when(!shown, |d| d.hidden()).child(view);
        // The page frame. In Dart the Nexus page draws this same frame
        // itself, because there it depends on the right sidebar; until that
        // sidebar exists one frame here serves every page.
        let body = div()
            .debug_selector(|| "body".to_string())
            .id("body")
            .flex_1()
            .min_w_0()
            .when(!full, |d| {
                d.ml(px(if self.sidebar_drawn() { 0.0 } else { PANEL_GAP })).mr(px(PANEL_GAP)).mb(px(PANEL_GAP)).rounded(px(8.0)).border_1()
            })
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(p.surface.hsla())
            .border_color(p.border_subtle().with_alpha(0.6).hsla())
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, window, cx| this.select_main(window, cx)))
            .child(self.render_banners(cx))
            .child(
                // Every page stays alive; only the current one is shown.
                div()
                    .flex_1()
                    .relative()
                    .child(page_layer(self.nexus_page.clone().into(), page == Page::Nexus))
                    .child(page_layer(self.file_explorer_page.clone().into(), page == Page::FileExplorer))
                    .child(page_layer(self.settings_page.clone().into(), page == Page::Settings)),
            );

        let mut row = div().flex_1().min_h_0().flex().flex_row();
        if self.sidebar_drawn() && !full {
            let groups = wide.then(|| crate::groups::sidebar::render_group_section(self, p, cx));
            let agents = if wide { crate::agents::panel::render_agents_panel(self, p, cx) } else { None };
            row = row
                .child(render_sidebar(
                    self.sidebar_width,
                    // A selected member is then the only selection (owner, 2026-12-22).
                    page == Page::Nexus
                        && !matches!(self.nexus_page.read(cx).sidebar_pick(), crate::groups::model::SidebarPick::Member { .. })
                        && *self.nexus_page.read(cx).filter() == crate::groups::model::TabFilter::All,
                    self.sidebar_focus.is_focused(window).then_some(self.sidebar_index),
                    &self.sidebar_focus,
                    p,
                    groups,
                    &self.group_list.scroll.clone(),
                    agents,
                    cx,
                ))
                .child(render_resize_handle(
                    &HandleState {
                        hovered_since: self.handle_hovered_since,
                        dragging: self.sash_drag.is_some(),
                        dots: self.dots.visible(),
                    },
                    p,
                    cx,
                ));
        }

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.on_key_capture(e, window, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.on_tab_key(e, window, cx)))
            // A text field has Tab bound to its indent, which a multi-line
            // one runs: in a form the key leaves the field.
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                if this.move_focus(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &OutdentInline, window, cx| {
                if this.move_focus(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .bg(p.background.hsla())
            .text_color(p.text.hsla())
            .when_some(interface_font, |d, family| d.font_family(family))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.on_mouse_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.on_mouse_up(cx)))
            .when(!full, |d| d.child(title_bar))
            .child(row.child(body))
            // App-wide, at the bottom of the window: every page sees it.
            .when(!full, |d| d.child(self.transfer_bar.clone()))
            .children(
                self.modals
                    .layers()
                    .enumerate()
                    .map(|(i, (view, options))| {
                        let form = (i + 1 == self.modals.len()).then_some(&self.modal_focus);
                        Self::render_modal_layer(i, view.clone(), form, options, cx)
                    })
                    .collect::<Vec<_>>(),
            )
            .when_some(self.toasts.current(), |d, toast| d.child(render_toast(toast, p)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_toggles_back_to_the_previous_page() {
        let mut nav = Nav::default();
        nav.select(Page::FileExplorer);
        nav.toggle_settings();
        assert_eq!(nav.page, Page::Settings);
        nav.toggle_settings();
        assert_eq!(nav.page, Page::FileExplorer);
    }

    #[test]
    fn failed_import_gets_a_retry_banner() {
        let banners = startup_banners(&FirstRunImport::Failed("disk full".into()), &[]);
        assert_eq!(banners.len(), 1);
        assert!(banners[0].retry);
        assert!(banners[0].text.contains("disk full"));
        assert!(startup_banners(&FirstRunImport::NothingToCopy, &[]).is_empty());
    }

    #[test]
    fn load_error_banner_names_the_file() {
        let errors = [
            (PathBuf::from(r"C:\u\.nexus_fx-rs\sessions.json"), Some("expected value at line 1".to_string())),
            (PathBuf::from(r"C:\u\.nexus_fx-rs\known_hosts.json"), None),
        ];
        let banners = startup_banners(&FirstRunImport::AlreadyInitialised, &errors);
        assert_eq!(banners.len(), 1);
        assert!(!banners[0].retry);
        assert!(banners[0].text.contains(r"C:\u\.nexus_fx-rs\sessions.json"));
        assert!(banners[0].text.contains("expected value at line 1"));
    }

    use gpui::{Modifiers, TestAppContext, VisualTestContext, point};
    use nexus_core::paths::AppPaths;
    use nexus_core::settings::{AppTheme, TerminalThemeMode};
    use nexus_core::workspace::WorkspaceConfig;

    use crate::widgets::dialog::{open_modal, swallow_mouse_down};

    /// A modal with a 200 x 100 card in the middle of the (1920 x 1080) test window.
    struct TestModal {
        focus: FocusHandle,
        handles_escape: bool,
    }

    impl Render for TestModal {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let handles_escape = self.handles_escape;
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(move |_, e: &KeyDownEvent, _, cx| {
                    if handles_escape && e.keystroke.key == "escape" {
                        cx.stop_propagation();
                    }
                }))
                .child(swallow_mouse_down(div().id("card").w(px(200.0)).h(px(100.0))))
        }
    }

    const CENTRE: gpui::Point<gpui::Pixels> = point(px(960.0), px(540.0));
    const OUTSIDE: gpui::Point<gpui::Pixels> = point(px(20.0), px(300.0));

    fn root_window(cx: &mut TestAppContext) -> (Entity<Root>, &mut VisualTestContext) {
        let home = std::env::temp_dir().join(format!("nexus-root-test-{}", std::process::id()));
        let workspace = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(&home, &home.join("Documents")),
            prompter: Arc::new(nexus_core::known_hosts::RejectAll),
            runtime: None,
        });
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::FollowAppTheme });
        });
        cx.add_window_view(|window, cx| Root::new(workspace, "Test".into(), window, cx))
    }

    fn open_test_modal(cx: &mut VisualTestContext, handles_escape: bool) -> FocusHandle {
        let focus = cx.update(|_, cx| cx.focus_handle());
        let view = cx.update(|_, cx| cx.new(|_| TestModal { focus: focus.clone(), handles_escape }));
        cx.update(|window, cx| open_modal(window, cx, view, focus.clone()));
        cx.run_until_parked();
        focus
    }

    fn is_open(root: &Entity<Root>, cx: &mut VisualTestContext) -> bool {
        root.read_with(cx, |r, _| r.modals.is_open())
    }

    #[gpui::test]
    fn escape_closes_the_top_modal(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        open_test_modal(cx, false);
        assert!(is_open(&root, cx));
        cx.simulate_keystrokes("escape");
        assert!(!is_open(&root, cx));
    }

    #[gpui::test]
    fn a_modal_that_handles_escape_stays_open(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        open_test_modal(cx, true);
        cx.simulate_keystrokes("escape");
        assert!(is_open(&root, cx));
    }

    #[gpui::test]
    fn a_barrier_click_closes_but_clicks_in_the_card_do_not(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        open_test_modal(cx, false);
        cx.simulate_mouse_down(CENTRE, MouseButton::Right, Modifiers::default());
        assert!(is_open(&root, cx), "a right click inside the card must not close it");
        cx.simulate_click(CENTRE, Modifiers::default());
        assert!(is_open(&root, cx), "clicks inside the card must not close it");
        cx.simulate_click(OUTSIDE, Modifiers::default());
        assert!(!is_open(&root, cx));
        open_test_modal(cx, false);
        cx.simulate_mouse_down(OUTSIDE, MouseButton::Right, Modifiers::default());
        assert!(!is_open(&root, cx), "a right click on the barrier closes it too");
    }

    #[gpui::test]
    fn a_barrier_that_does_not_dismiss_keeps_the_modal(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let focus = cx.update(|_, cx| cx.focus_handle());
        let view = cx.update(|_, cx| cx.new(|_| TestModal { focus: focus.clone(), handles_escape: false }));
        let options = ModalOptions { dismiss_on_barrier: false, ..Default::default() };
        cx.update(|window, cx| crate::widgets::dialog::open_modal_with(window, cx, view, focus, options));
        cx.run_until_parked();
        cx.simulate_click(OUTSIDE, Modifiers::default());
        assert!(is_open(&root, cx));
    }

    #[gpui::test]
    fn focus_moves_to_the_modal_and_back(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let before = cx.update(|_, cx| cx.focus_handle());
        cx.update(|window, cx| window.focus(&before, cx));
        let first = open_test_modal(cx, false);
        assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(first.clone()));
        // A second modal (a menu opened from a dialog) hands focus back to the first.
        let second = open_test_modal(cx, false);
        assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(second));
        root.update_in(cx, |r, _, cx| r.pop_modal(cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(first));
        root.update_in(cx, |r, _, cx| r.pop_modal(cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(before));
    }
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext, point};
    use nexus_core::paths::AppPaths;
    use nexus_core::settings::TerminalThemeMode;
    use nexus_core::workspace::WorkspaceConfig;

    fn root_window(cx: &mut TestAppContext) -> (Entity<Root>, &mut VisualTestContext) {
        // One home per test: tests run in parallel and a store being seeded
        // by one must not be read half-written by another.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("nexus-shortcut-test-{}-{n}", std::process::id()));
        let workspace = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(&home, &home.join("Documents")),
            prompter: Arc::new(nexus_core::known_hosts::RejectAll),
            runtime: None,
        });
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::FollowAppTheme });
        });
        let (root, cx) = cx.add_window_view(|window, cx| Root::new(workspace, "Test".into(), window, cx));
        let focus = root.read_with(cx, |r, _| r.focus.clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        // The File Explorer page lists its folders on the workspace's
        // threads once it is shown.
        cx.executor().allow_parking();
        (root, cx)
    }

    fn page(root: &Entity<Root>, cx: &mut VisualTestContext) -> Page {
        root.read_with(cx, |r, _| r.nav.page)
    }

    fn modal_open(root: &Entity<Root>, cx: &mut VisualTestContext) -> bool {
        root.read_with(cx, |r, _| r.modals.is_open())
    }

    #[gpui::test]
    fn ctrl_b_toggles_the_sidebar(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        assert!(!root.read_with(cx, |r, _| r.sidebar_visible));
        cx.simulate_keystrokes("ctrl-b");
        assert!(root.read_with(cx, |r, _| r.sidebar_visible));
        cx.simulate_keystrokes("ctrl-b");
        assert!(!root.read_with(cx, |r, _| r.sidebar_visible));
    }

    #[gpui::test]
    fn alt_digits_switch_pages_and_alt_4_toggles_settings(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("alt-3");
        assert_eq!(page(&root, cx), Page::FileExplorer);
        cx.simulate_keystrokes("alt-4");
        assert_eq!(page(&root, cx), Page::Settings);
        cx.simulate_keystrokes("alt-4");
        assert_eq!(page(&root, cx), Page::FileExplorer);
        cx.simulate_keystrokes("alt-2");
        assert_eq!(page(&root, cx), Page::Nexus);
        cx.simulate_keystrokes("ctrl-shift-e");
        assert_eq!(page(&root, cx), Page::FileExplorer);
        cx.simulate_keystrokes("ctrl-shift-x");
        assert_eq!(page(&root, cx), Page::Nexus);
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn clicking_the_brand_opens_the_sessions_dialog(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.run_until_parked();
        assert!(!modal_open(&root, cx));
        click("title-brand", cx);
        assert!(modal_open(&root, cx));
        // `_TitleBarBrand`: 6 px from the left edge, 28 px high, centred in the 38 px bar.
        let brand = cx.debug_bounds("title-brand").unwrap();
        assert_eq!((f32::from(brand.left()), f32::from(brand.top()), f32::from(brand.size.height)), (6.0, 5.0, 28.0));
        assert!(f32::from(brand.size.width) <= 260.0);
    }

    #[gpui::test]
    fn the_title_bar_buttons_open_the_pages_and_the_sidebar_has_no_settings(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sidebar-settings").is_none());
        assert!(cx.debug_bounds("sessions-heading").is_some());
        click("title-explorer", cx);
        assert_eq!(page(&root, cx), Page::FileExplorer);
        click("title-settings", cx);
        assert_eq!(page(&root, cx), Page::Settings);
        click("title-settings", cx);
        assert_eq!(page(&root, cx), Page::FileExplorer, "back to the page it was opened from");
        click("title-terminal", cx);
        assert_eq!(page(&root, cx), Page::Nexus);
        // Name, page buttons, then at the right: fullscreen, settings, window buttons.
        let left = |id: &'static str, cx: &mut VisualTestContext| f32::from(cx.debug_bounds(id).unwrap().left());
        let order = ["title-brand", "title-terminal", "title-explorer", "title-fullscreen", "title-settings", "title-minimize"]
            .map(|id| left(id, cx));
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    }

    #[gpui::test]
    fn the_mode_switcher_drops_its_labels_in_a_narrow_window(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let widths = |window: f32, cx: &mut VisualTestContext| {
            cx.simulate_resize(gpui::size(px(window), px(600.0)));
            cx.run_until_parked();
            ["title-terminal", "title-explorer", "title-modes"].map(|id| f32::from(cx.debug_bounds(id).unwrap().size.width))
        };
        let wide = widths(1200.0, cx);
        // The smallest window (`window_min_size` in main.rs).
        let narrow = widths(800.0, cx);
        // 14 px icon and 8 px at each side.
        assert_eq!(narrow[..2], [30.0, 30.0]);
        assert!(wide[0] > 60.0 && wide[1] > 60.0, "{wide:?}");
        let modes = cx.debug_bounds("title-modes").unwrap();
        assert_eq!((f32::from(modes.top()), f32::from(modes.size.height)), (5.0, 28.0));
        // The icons alone still switch.
        click("title-explorer", cx);
        assert_eq!(page(&root, cx), Page::FileExplorer);
        click("title-terminal", cx);
        assert_eq!(page(&root, cx), Page::Nexus);
    }

    /// The owner, 2026-12-25: above and below the title bar's switcher, at the
    /// window's edges and between the panels.
    #[gpui::test]
    fn the_gaps_around_the_panels_are_all_the_same(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_resize(gpui::size(px(1200.0), px(700.0)));
        if cx.debug_bounds("sidebar").is_none() {
            root.update(cx, |r, cx| r.toggle_sidebar(cx));
        }
        cx.run_until_parked();
        let [modes, sidebar, body] = ["title-modes", "sidebar", "body"].map(|id| cx.debug_bounds(id).expect(id));
        let gaps = [
            modes.top(),
            sidebar.top() - modes.bottom(),
            body.top() - modes.bottom(),
            sidebar.left(),
            body.left() - sidebar.right(),
            px(1200.0) - body.right(),
            px(700.0) - body.bottom(),
            px(700.0) - sidebar.bottom(),
        ];
        assert_eq!(gaps.map(f32::from), [5.0; 8]);
        // Without the sidebar the page takes its place.
        root.update(cx, |r, cx| r.toggle_sidebar(cx));
        cx.run_until_parked();
        assert_eq!(f32::from(cx.debug_bounds("body").unwrap().left()), 5.0);
    }

    #[gpui::test]
    fn the_sidebar_has_no_file_explorer_and_hides_on_its_page(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sessions-heading").is_some());
        assert!(cx.debug_bounds("File Explorer").is_none(), "the title bar opens it");
        click("title-explorer", cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("sidebar").is_none(), "no sidebar on the File Explorer");
        assert!(cx.debug_bounds("title-sidebar").is_none(), "nor its button");
        click("title-terminal", cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("sidebar").is_some(), "back with the Terminal");
        assert!(cx.debug_bounds("title-sidebar").is_some());
        assert!(root.read_with(cx, |r, _| r.sidebar_visible));
    }

    #[gpui::test]
    fn arrow_keys_never_land_on_settings(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("alt-s");
        for key in ["down", "down", "down", "j", "up", "k", "up"] {
            cx.simulate_keystrokes(key);
            assert_ne!(page(&root, cx), Page::Settings, "after {key}");
        }
    }

    fn move_to(x: f32, y: f32, cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(point(px(x), px(y)), None, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn dots(root: &Entity<Root>, cx: &mut VisualTestContext) -> bool {
        root.read_with(cx, |r, _| r.dots.visible())
    }

    #[gpui::test]
    fn the_grip_dots_follow_the_pointer_and_hide_after_three_idle_seconds(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        // No sidebar, no handle: nothing to show.
        move_to(900.0, 500.0, cx);
        assert!(!dots(&root, cx));
        cx.simulate_keystrokes("ctrl-b");
        move_to(910.0, 500.0, cx);
        assert!(dots(&root, cx), "any movement in the window shows them");
        cx.executor().advance_clock(Duration::from_millis(2900));
        cx.run_until_parked();
        assert!(dots(&root, cx));
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        assert!(!dots(&root, cx));
    }

    #[gpui::test]
    fn working_in_the_page_hides_the_grip_dots_until_a_sidebar_is_touched(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-b");
        move_to(900.0, 500.0, cx);
        assert!(dots(&root, cx));
        cx.simulate_click(point(px(900.0), px(500.0)), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(!dots(&root, cx));
        move_to(950.0, 520.0, cx);
        assert!(!dots(&root, cx), "moving over the page does not bring them back");
        let sidebar = cx.debug_bounds("sidebar").expect("the sidebar").center();
        move_to(f32::from(sidebar.x), f32::from(sidebar.y), cx);
        assert!(dots(&root, cx));
    }

    #[gpui::test]
    fn the_handle_sits_between_the_sidebar_and_the_page(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        let width = root.read_with(cx, |r, _| r.sidebar_width);
        let sidebar = cx.debug_bounds("sidebar").expect("the sidebar");
        let handle = cx.debug_bounds("resize-handle").expect("the handle");
        let body = cx.debug_bounds("body").expect("the page frame");
        assert_eq!((f32::from(sidebar.left()), f32::from(sidebar.size.width)), (PANEL_GAP, width));
        assert_eq!((handle.left(), f32::from(handle.size.width)), (sidebar.right(), 5.0));
        assert_eq!(body.left(), handle.right(), "the page gives up the sidebar and the handle, nothing more");
        // Hovering the handle marks it busy at once; the bar follows after its delay.
        let on = handle.center();
        move_to(f32::from(on.x), f32::from(on.y), cx);
        assert!(root.read_with(cx, |r, _| r.handle_hovered_since.is_some()));
        move_to(900.0, 500.0, cx);
        assert!(root.read_with(cx, |r, _| r.handle_hovered_since.is_none()));
        // Without the sidebar the page keeps a 3 px margin.
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert_eq!(f32::from(cx.debug_bounds("body").unwrap().left()), PANEL_GAP);
        assert!(cx.debug_bounds("resize-handle").is_none());
    }

    #[gpui::test]
    fn hiding_the_sidebar_forgets_the_handle(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        let on = cx.debug_bounds("resize-handle").expect("the handle").center();
        move_to(f32::from(on.x), f32::from(on.y), cx);
        cx.simulate_mouse_down(on, MouseButton::Left, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(root.read_with(cx, |r, _| r.sash_drag.is_some() && r.handle_hovered_since.is_some() && r.dots.visible()));
        // Ctrl+B while the handle is hovered and dragged: no handle is left.
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        root.read_with(cx, |r, _| {
            assert!(r.sash_drag.is_none(), "the drag ends");
            assert!(r.handle_hovered_since.is_none(), "a new handle must not start with its bar drawn");
            assert_eq!(r.dots, DotsState::default());
        });
    }

    #[gpui::test]
    fn alt_arrows_step_the_sidebar_width(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let width = |root: &Entity<Root>, cx: &mut VisualTestContext| root.read_with(cx, |r, _| r.sidebar_width);
        let before = width(&root, cx);
        cx.simulate_keystrokes("alt-right");
        assert_eq!(width(&root, cx), before + 30.0);
        assert!(root.read_with(cx, |r, _| r.sidebar_visible), "resizing shows the sidebar");
        cx.simulate_keystrokes("alt-left alt-left");
        assert_eq!(width(&root, cx), before - 30.0);
    }

    #[gpui::test]
    fn alt_s_focuses_the_sidebar_and_its_keys_navigate(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("alt-s");
        assert!(root.read_with(cx, |r, _| r.sidebar_visible));
        assert!(cx.update(|window, cx| root.read(cx).sidebar_focus.is_focused(window)));
        // Terminal is the only item: the keys stay on it.
        cx.simulate_keystrokes("j");
        assert_eq!(page(&root, cx), Page::Nexus);
        cx.simulate_keystrokes("k");
        assert_eq!(page(&root, cx), Page::Nexus);
        assert!(cx.update(|window, cx| root.read(cx).sidebar_focus.is_focused(window)), "focus stays while moving");
        cx.simulate_keystrokes("enter");
        assert!(!cx.update(|window, cx| root.read(cx).sidebar_focus.is_focused(window)), "Enter hands focus back");
        cx.simulate_keystrokes("alt-s escape");
        assert!(!cx.update(|window, cx| root.read(cx).sidebar_focus.is_focused(window)), "Escape leaves the sidebar");
    }

    #[gpui::test]
    fn ctrl_shift_p_opens_the_palette_and_a_theme_row_applies(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-shift-p");
        cx.run_until_parked();
        assert!(modal_open(&root, cx));
        // Global shortcuts do not apply while it is open.
        cx.simulate_keystrokes("ctrl-b");
        assert!(!root.read_with(cx, |r, _| r.sidebar_visible));
        cx.simulate_input("nord");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(!modal_open(&root, cx));
        assert_eq!(cx.update(|_, cx| cx.global::<Theme>().app), AppTheme::Nord);
    }

    #[gpui::test]
    fn arrows_move_the_palette_selection_and_escape_closes_it(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-shift-p");
        cx.run_until_parked();
        // LOCAL, Show Keyboard Shortcuts, Open Sessions Manager, Toggle Split
        // View, then the themes: the third is Light.
        cx.simulate_keystrokes("down down down down down down enter");
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| cx.global::<Theme>().app), AppTheme::Light);
        cx.simulate_keystrokes("ctrl-shift-p");
        cx.run_until_parked();
        assert!(modal_open(&root, cx));
        cx.simulate_keystrokes("escape");
        assert!(!modal_open(&root, cx));
    }

    #[gpui::test]
    fn ctrl_q_asks_before_exiting(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-q");
        cx.run_until_parked();
        assert!(modal_open(&root, cx));
        cx.simulate_keystrokes("escape");
        assert!(!modal_open(&root, cx), "cancelling keeps the app running");
    }

    #[gpui::test]
    fn quick_connect_opens_the_sessions_only_palette(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("ctrl-space");
        cx.run_until_parked();
        assert!(modal_open(&root, cx));
        cx.simulate_keystrokes("escape");
        assert!(!modal_open(&root, cx));
    }

    fn modal_count(root: &Entity<Root>, cx: &mut VisualTestContext) -> usize {
        root.read_with(cx, |r, _| r.modals.len())
    }

    #[gpui::test]
    fn alt_1_opens_the_sessions_dialog_and_delete_asks_first(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.simulate_keystrokes("alt-1");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        let before = root.read_with(cx, |r, _| r.workspace.sessions().lock().unwrap().sessions().len());
        // The list has the keyboard: Delete asks, over the dialog.
        cx.simulate_keystrokes("delete");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1, "cancelling keeps the dialog");
        let after = root.read_with(cx, |r, _| r.workspace.sessions().lock().unwrap().sessions().len());
        assert_eq!(before, after, "nothing deleted without the confirmation");
        // Ctrl+Shift+N asks for a folder name; Escape cancels it.
        cx.simulate_keystrokes("ctrl-shift-n");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        // `/` focuses the search box; Escape there leaves it, a second closes.
        cx.simulate_keystrokes("/ escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1, "the first Escape only leaves the search box");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!modal_open(&root, cx));
    }

    #[gpui::test]
    fn the_startup_hook_and_the_palette_open_the_sessions_dialog(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        root.update_in(cx, |r, window, cx| r.on_startup(true, window, cx));
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!modal_open(&root, cx));
        cx.simulate_keystrokes("ctrl-shift-p");
        cx.run_until_parked();
        cx.simulate_input("Open Sessions");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1, "the palette closed and the dialog opened");
    }
}

/// A `Root` window on a fresh, private home for gpui tests in other modules.
#[cfg(test)]
pub mod test_support {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use nexus_core::paths::AppPaths;
    use nexus_core::settings::TerminalThemeMode;
    use nexus_core::workspace::WorkspaceConfig;

    pub fn root_window(cx: &mut TestAppContext) -> (Entity<Root>, &mut VisualTestContext) {
        root_window_with(cx, |_| {})
    }

    /// As [`root_window`], after `prepare` has put what the test needs into
    /// the fresh home: the workspace reads it when it starts.
    pub fn root_window_with(
        cx: &mut TestAppContext,
        prepare: impl FnOnce(&AppPaths),
    ) -> (Entity<Root>, &mut VisualTestContext) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("nexus-support-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let paths = AppPaths::with_roots(&home, &home.join("Documents"));
        prepare(&paths);
        let workspace = Workspace::start(WorkspaceConfig {
            paths,
            prompter: Arc::new(nexus_core::known_hosts::RejectAll),
            runtime: None,
        });
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::FollowAppTheme });
        });
        let (root, cx) = cx.add_window_view(|window, cx| Root::new(workspace, "Test".into(), window, cx));
        let focus = root.read_with(cx, |r, _| r.focus.clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        (root, cx)
    }

    /// A key pressed and let go, as a keyboard sends it. `simulate_keystrokes`
    /// sends the press alone, and gpui clicks the focused element when Enter
    /// or Space is let go.
    pub fn press_and_release(cx: &mut VisualTestContext, key: &'static str) {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        cx.simulate_event(gpui::KeyUpEvent { keystroke: gpui::Keystroke::parse(key).unwrap() });
        cx.run_until_parked();
    }

    /// The modal on top, when it is a `V`.
    pub fn top_modal<V: 'static>(root: &Entity<Root>, cx: &mut VisualTestContext) -> Option<Entity<V>> {
        root.read_with(cx, |r, _| r.modals.top().and_then(|(view, _)| view.clone().downcast::<V>().ok()))
    }

    pub fn modal_count(root: &Entity<Root>, cx: &mut VisualTestContext) -> usize {
        root.read_with(cx, |r, _| r.modals.len())
    }
}

/// The startup question about moving the sessions of the old single file
/// into files (`session_migration_prompt_test.dart`).
#[cfg(test)]
mod startup_tests {
    use super::test_support::{modal_count, root_window, root_window_with, top_modal};
    use super::*;
    use crate::widgets::app_dialog::ConfirmDialog;
    use crate::widgets::dialog::DraggableDialog;
    use gpui::{TestAppContext, VisualTestContext};
    use nexus_core::paths::AppPaths;
    use nexus_core::sessions::manager::SessionManager;
    use nexus_core::sessions::model::{SessionProfile, SessionProtocol};

    /// A home whose sessions are still in the old `sessions.json`: the
    /// seeded LOCAL and one more.
    fn legacy_home(paths: &AppPaths) {
        let mut m = SessionManager::load(paths.legacy_sessions_file());
        let mut p = SessionProfile::new("web".into(), "web01".into(), chrono::Local::now().naive_local());
        p.protocol = SessionProtocol::Ssh;
        p.host = "web01.example".into();
        m.create_session(p).unwrap();
    }

    /// The window on such a home, the old file and the sessions folder.
    fn legacy_window(cx: &mut TestAppContext) -> (Entity<Root>, PathBuf, PathBuf, &mut VisualTestContext) {
        let mut legacy = PathBuf::new();
        let (root, cx) = root_window_with(cx, |paths| {
            legacy_home(paths);
            legacy = paths.legacy_sessions_file();
        });
        let folder = with_sessions(&root, cx, |m| m.storage_folder().to_path_buf());
        assert!(legacy.is_file());
        (root, legacy, folder, cx)
    }

    fn with_sessions<R>(root: &Entity<Root>, cx: &mut VisualTestContext, f: impl FnOnce(&SessionManager) -> R) -> R {
        let sessions = root.read_with(cx, |r, _| r.workspace.sessions());
        let m = sessions.lock().unwrap_or_else(|e| e.into_inner());
        f(&m)
    }

    fn start(root: &Entity<Root>, show_sessions_dialog: bool, cx: &mut VisualTestContext) {
        root.update_in(cx, |r, window, cx| r.on_startup(show_sessions_dialog, window, cx));
        cx.run_until_parked();
    }

    /// The question on top, when the top dialog is one.
    fn asked(root: &Entity<Root>, cx: &mut VisualTestContext) -> Option<ConfirmSpec> {
        top_modal::<ConfirmDialog>(root, cx).map(|d| d.read_with(cx, |d, _| d.spec().clone()))
    }

    fn sessions_dialog_is_on_top(root: &Entity<Root>, cx: &mut VisualTestContext) -> bool {
        top_modal::<DraggableDialog>(root, cx).is_some()
    }

    fn press(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    #[test]
    fn the_question_and_the_notice_use_darts_words() {
        let one = migration_question(1, "D:\\Sessions");
        assert_eq!(one.title, "Move sessions to files?");
        assert_eq!(one.message, "Move 1 session to one file each in D:\\Sessions?");
        assert_eq!(
            one.detail.as_deref(),
            Some(
                "The old sessions.json is kept as sessions.json.migrated. If this folder is synced from another PC, wait for the sync to finish first."
            )
        );
        assert_eq!((one.confirm_label.as_ref(), one.cancel_label.as_ref()), ("Move", "Not now"));
        assert!(!one.danger);
        assert_eq!(migration_question(12, "/s").message, "Move 12 sessions to one file each in /s?");

        let failed = migration_failed("It is a file.".into());
        assert_eq!(failed.title, "Sessions were not moved");
        assert_eq!(failed.message, "It is a file.");
        assert_eq!(failed.detail.as_deref(), Some("The old sessions.json is still in use."));
        // `showAppConfirm`'s default labels.
        assert_eq!((failed.confirm_label.as_ref(), failed.cancel_label.as_ref()), ("OK", "Cancel"));
    }

    #[gpui::test]
    fn no_question_without_a_pending_move(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        assert_eq!(with_sessions(&root, cx, |m| m.pending_migration()), None);
        start(&root, false, cx);
        assert_eq!(modal_count(&root, cx), 0, "nothing to ask, and no dialog wanted");
        start(&root, true, cx);
        assert_eq!(modal_count(&root, cx), 1);
        assert!(sessions_dialog_is_on_top(&root, cx));
    }

    // 'asks before moving, naming the count and the folder, and moves on yes'
    #[gpui::test]
    fn move_writes_the_files_and_opens_the_dialog(cx: &mut TestAppContext) {
        let (root, legacy, folder, cx) = legacy_window(cx);
        start(&root, true, cx);
        assert_eq!(modal_count(&root, cx), 1, "the question comes before the Sessions dialog");
        let question = asked(&root, cx).expect("the question");
        assert_eq!(question.title, "Move sessions to files?");
        assert_eq!(question.message, format!("Move 2 sessions to one file each in {}?", folder.display()));
        assert!(!folder.exists(), "nothing is moved before the answer");

        press("confirm-ok", cx);
        assert!(with_sessions(&root, cx, |m| m.uses_folder()));
        assert!(folder.join("LOCAL.nxsh").is_file() && folder.join("web01.nxsh").is_file());
        assert!(!legacy.exists(), "the old file is kept under another name");
        assert!(legacy.with_file_name("sessions.json.migrated").is_file());
        assert_eq!(modal_count(&root, cx), 1);
        assert!(sessions_dialog_is_on_top(&root, cx), "then the Sessions dialog");
    }

    // 'Not now leaves sessions.json in use'
    #[gpui::test]
    fn not_now_keeps_the_legacy_file_and_opens_the_dialog(cx: &mut TestAppContext) {
        let (root, legacy, folder, cx) = legacy_window(cx);
        start(&root, true, cx);
        assert!(asked(&root, cx).is_some());
        press("confirm-cancel", cx);
        assert!(!with_sessions(&root, cx, |m| m.uses_folder()));
        assert!(legacy.is_file());
        assert!(!folder.exists());
        assert_eq!(with_sessions(&root, cx, |m| m.pending_migration()), Some(2), "asked again next time");
        assert_eq!(modal_count(&root, cx), 1);
        assert!(sessions_dialog_is_on_top(&root, cx));
    }

    #[gpui::test]
    fn escape_is_not_now_and_no_dialog_opens_when_none_is_wanted(cx: &mut TestAppContext) {
        let (root, legacy, _, cx) = legacy_window(cx);
        start(&root, false, cx);
        assert!(asked(&root, cx).is_some(), "asked even when the Sessions dialog is off");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
        assert!(legacy.is_file());
        assert!(!with_sessions(&root, cx, |m| m.uses_folder()));
    }

    /// Final review: the Sessions dialog that follows the question hands the
    /// keyboard back to the window, not to the question's button.
    #[gpui::test]
    fn the_shortcuts_work_after_the_question_and_the_sessions_dialog(cx: &mut TestAppContext) {
        let (root, _, _, cx) = legacy_window(cx);
        start(&root, true, cx);
        press("confirm-cancel", cx);
        assert!(sessions_dialog_is_on_top(&root, cx));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);

        let before = root.read_with(cx, |r, _| r.sidebar_visible);
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert_ne!(root.read_with(cx, |r, _| r.sidebar_visible), before, "Ctrl+B reaches the window");
    }

    #[gpui::test]
    fn a_failed_move_is_explained_and_the_legacy_file_stays(cx: &mut TestAppContext) {
        let (root, legacy, folder, cx) = legacy_window(cx);
        // Something took the folder's place after the app started.
        std::fs::write(&folder, b"not a folder").unwrap();
        start(&root, true, cx);
        press("confirm-ok", cx);

        let notice = asked(&root, cx).expect("the notice");
        assert_eq!(notice.title, "Sessions were not moved");
        assert!(!notice.message.is_empty(), "the reason");
        assert_eq!(notice.detail.as_deref(), Some("The old sessions.json is still in use."));
        assert_eq!(modal_count(&root, cx), 1, "the Sessions dialog waits for the notice");
        assert!(legacy.is_file());
        assert!(!with_sessions(&root, cx, |m| m.uses_folder()));
        assert_eq!(with_sessions(&root, cx, |m| m.sessions().len()), 2, "the sessions are still there");

        press("confirm-ok", cx);
        assert_eq!(modal_count(&root, cx), 1);
        assert!(sessions_dialog_is_on_top(&root, cx));
    }
}
