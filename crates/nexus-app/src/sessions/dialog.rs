//! The Sessions dialog (`sessions_screen.dart` `SessionsScreen` in dialog
//! mode and `SessionsDialog.show`, commit 313ba7f): toolbar, breadcrumb,
//! the 8-column table, right-click menus, drag-move and the footer.

use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use gpui::Focusable;
use gpui::{
    AnyElement, AnyView, App, AppContext, BoxShadow, ClickEvent, Context, Div, DragMoveEvent, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render,
    ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, Window, div, point,
    prelude::FluentBuilder, px, relative, svg,
};
use gpui_component::input::{Input, InputEvent, InputState};
use nexus_core::sessions::SessionsError;
use nexus_core::sessions::manager::{ItemRef, SessionManager};
use nexus_core::sessions::model::{SessionProfile, SessionProtocol};
use nexus_core::settings::SettingsStore;
use nexus_core::terminal::input::Mods;
use nexus_core::groups::GroupOp;
use nexus_core::workspace::Workspace;

use crate::groups::sidebar::add_to_group_entry;

use crate::assets::IconName;
use crate::properties::dialog::PropertiesDialog;
use crate::sessions::credentials::ChangeCredentialsDialog;
use crate::sessions::list::{COLUMNS, ListCommand, Row, SessionList, column_values};
use crate::sessions::menus::{FOLDER_YELLOW, MenuEntryKind, MenuTarget, menu_for, new_menu, wired_only};
use crate::shell::root::Root;
use crate::shell::title_bar::dart_tooltip;
use crate::shell::toast::ToastKind;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::app_dialog::{AppDialogSpec, ConfirmSpec, DIALOG_WIDTH, app_button, app_confirm, app_dialog, dialog_layer};
use crate::widgets::dialog::{DraggableDialog, close_modal, close_modal_view, open_modal};
use crate::widgets::field::text_field;
use crate::widgets::key_focus::key_stop;
use crate::widgets::menu::{MenuItem, show_popup_menu};

/// `_buildTableHeader` / row flex weights: Name, Host, User Name, Protocol,
/// Port, Route, Description, Modified.
const WEIGHTS: [f32; 8] = [3.0, 2.0, 2.0, 1.0, 1.0, 2.0, 3.0, 2.0];
const ROW_HEIGHT: f32 = 30.0;
/// `Color(0xFF64B5F6)` (local) and `Color(0xFFFF7043)` (SSH) session icons.
const LOCAL_BLUE: Rgba8 = Rgba8::hex(0x64B5F6);
const SSH_ORANGE: Rgba8 = Rgba8::hex(0xFF7043);

/// What the dialog asks the rest of the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionsEvent {
    /// Open a tab for this session (`onConnectSessions`).
    Connect(String),
    /// Open a File Explorer tab on this session's node (`onOpenInFileExplorer`).
    OpenInExplorer(String),
}

/// What Delete asks before it deletes (`_deleteSelected`).
#[derive(Clone, Debug, PartialEq)]
pub struct DeletePrompt {
    pub title: String,
    pub body: String,
    pub confirm_label: &'static str,
    pub item: ItemRef,
}

/// The confirmation for deleting `row`; `None` for the `..` row or a row
/// that no longer exists.
pub fn delete_prompt(row: &Row, m: &SessionManager) -> Option<DeletePrompt> {
    match row {
        Row::Session(id) => {
            let s = m.session(id)?;
            let deps = m.dependent_sessions(id).len();
            let body = if deps > 0 {
                format!(
                    "This session is currently used as a Jump Host for {deps} other session(s). Deleting it will reset those sessions to Direct connection. Continue?"
                )
            } else {
                "Are you sure you want to permanently delete this session?".to_string()
            };
            Some(DeletePrompt {
                title: format!("Delete Session \"{}\"?", s.name),
                body,
                confirm_label: "Delete",
                item: ItemRef::Session(id.clone()),
            })
        }
        Row::Folder(id) => {
            let f = m.folders().iter().find(|f| f.id == *id)?;
            Some(DeletePrompt {
                title: format!("Delete Folder \"{}\"?", f.name),
                body: "Deleting this folder will delete all subfolders and sessions inside it. Continue?".to_string(),
                confirm_label: "Delete All",
                item: ItemRef::Folder(id.clone()),
            })
        }
        Row::Parent => None,
    }
}

/// Opening more sessions than this at once asks first (`_confirmOpenAbove`).
const CONFIRM_OPEN_ABOVE: usize = 10;

/// The title and message of the question before `count` sessions open at
/// once; `None` when they just open (`_connectSessions`).
pub fn open_many_prompt(count: usize) -> Option<(String, String)> {
    (count > CONFIRM_OPEN_ABOVE).then(|| {
        (
            format!("Open {count} sessions?"),
            format!("This starts {count} connections at once, each in its own tab."),
        )
    })
}

/// What deleting a multi-selection asks (`_deleteSessions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteManyPrompt {
    pub title: String,
    pub body: String,
    /// Set when sessions outside the selection use some of them as a jump
    /// host.
    pub detail: Option<String>,
}

pub fn delete_many_prompt(ids: &[String], m: &SessionManager) -> DeleteManyPrompt {
    let count = ids.len();
    let mut dependents: Vec<&str> = ids
        .iter()
        .flat_map(|id| m.dependent_sessions(id))
        .map(|s| s.id.as_str())
        .filter(|dependent| !ids.iter().any(|id| id == dependent))
        .collect();
    dependents.sort_unstable();
    dependents.dedup();
    DeleteManyPrompt {
        title: format!("Delete {count} sessions?"),
        body: format!("Are you sure you want to permanently delete these {count} sessions?"),
        detail: (!dependents.is_empty()).then(|| {
            format!(
                "Some of them are used as a Jump Host by {} other session(s). Those sessions will be reset to Direct connection.",
                dependents.len()
            )
        }),
    }
}

/// Deletes after the confirmation. `delete_session` resets the sessions
/// that used it as a jump host to Direct.
pub fn apply_delete(item: &ItemRef, m: &mut SessionManager) -> Result<(), SessionsError> {
    match item {
        ItemRef::Session(id) => m.delete_session(id),
        ItemRef::Folder(id) => m.delete_folder(id),
    }
}

fn session_ids(m: &SessionManager) -> Vec<String> {
    m.sessions().iter().map(|s| s.id.clone()).collect()
}

/// A row being dragged (`_SessionDragPayload`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragPayload {
    /// `Row::Folder` or `Row::Session`.
    pub row: Row,
    pub name: String,
    pub parent_id: Option<String>,
}

impl DragPayload {
    fn id(&self) -> &str {
        match &self.row {
            Row::Folder(id) | Row::Session(id) => id,
            Row::Parent => "",
        }
    }
}

/// Where a row can be dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropTarget {
    /// The `All Sessions` crumb.
    Root,
    Crumb(String),
    /// The up-arrow button of the breadcrumb bar.
    Up,
    /// The `..` row.
    Parent,
    Folder(String),
}

fn parent_of(m: &SessionManager, folder: &str) -> Option<String> {
    m.folders().iter().find(|f| f.id == folder).and_then(|f| f.parent_id.clone())
}

/// `isFolderDescendantOf`: `candidate` is `ancestor` or sits below it.
fn is_descendant(m: &SessionManager, candidate: &str, ancestor: &str) -> bool {
    let mut current = Some(candidate.to_string());
    let mut steps = 0;
    while let Some(id) = current {
        if id == ancestor {
            return true;
        }
        steps += 1;
        if steps > m.folders().len() {
            return false;
        }
        current = parent_of(m, &id);
    }
    false
}

/// The folder a drop on `target` moves the payload into, or `None` when
/// the target refuses it (each `onWillAcceptWithDetails`). `current` is the
/// folder on screen.
pub fn drop_destination(
    target: &DropTarget,
    payload: &DragPayload,
    current: Option<&str>,
    m: &SessionManager,
) -> Option<Option<String>> {
    let is_folder = matches!(payload.row, Row::Folder(_));
    match target {
        DropTarget::Root => payload.parent_id.is_some().then_some(None),
        DropTarget::Crumb(f) | DropTarget::Folder(f) => {
            let refused = payload.id() == f
                || (is_folder && is_descendant(m, f, payload.id()))
                || payload.parent_id.as_deref() == Some(f.as_str());
            (!refused).then(|| Some(f.clone()))
        }
        DropTarget::Up => {
            let parent = parent_of(m, current?);
            (payload.parent_id != parent).then_some(parent)
        }
        DropTarget::Parent => {
            let current = current?;
            (payload.parent_id.as_deref() == Some(current)).then(|| parent_of(m, current))
        }
    }
}

pub(super) fn lock(sessions: &Arc<Mutex<SessionManager>>) -> MutexGuard<'_, SessionManager> {
    sessions.lock().unwrap_or_else(|e| e.into_inner())
}

/// A toast on the window's root (`ScaffoldMessenger.showSnackBar`).
fn toast(text: String, kind: ToastKind, secs: u64, window: &mut Window, cx: &mut App) {
    if let Some(Some(root)) = window.root::<Root>() {
        root.update(cx, |root, cx| root.show_toast(text.into(), kind, Duration::from_secs(secs), cx));
    }
}

/// An action's error. A storage problem is `storage_warning` by then, which
/// the dialog shows as a line above the table; anything else is a toast.
pub(super) fn report_error(what: &str, e: &SessionsError, secs: u64, window: &mut Window, cx: &mut App) {
    if !matches!(e, SessionsError::Storage(_)) {
        toast(format!("{what}: {e}"), ToastKind::Error, secs, window, cx);
    }
}

/// The dialog's content: everything below the draggable title bar.
pub struct SessionsDialog {
    /// For the session groups: `Add to group…` and deletes taking sessions
    /// out of every group.
    workspace: Workspace,
    sessions: Arc<Mutex<SessionManager>>,
    settings: Arc<Mutex<SettingsStore>>,
    list: SessionList,
    search: Entity<InputState>,
    focus: FocusHandle,
    /// The startup box, Connect and Close.
    footer: [FocusHandle; 3],
    scroll: ScrollHandle,
    show_at_startup: bool,
    /// The drop target under a dragged row that accepts it.
    drop_hover: Option<DropTarget>,
    /// A row took the current left press (a row tap keeps the search focus).
    row_pressed: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SessionsEvent> for SessionsDialog {}

impl SessionsDialog {
    /// Opens the dialog over `root` (title-bar button, Alt+1, the palette and
    /// startup). It opens once the root is no longer being updated.
    pub fn open(root: &Root, window: &mut Window, cx: &mut Context<Root>) {
        let workspace = root.workspace().clone();
        window.defer(cx, move |window, cx| Self::open_for(&workspace, window, cx));
    }

    /// `SessionsDialog.show`: title `Sessions`, `dns_outlined`, 800 x 500 up
    /// to 1020 x 660; the list has the keyboard.
    pub fn open_for(workspace: &Workspace, window: &mut Window, cx: &mut App) {
        Self::open_entity(workspace, window, cx);
    }

    /// `open_for`, returning the dialog's content.
    fn open_entity(workspace: &Workspace, window: &mut Window, cx: &mut App) -> Entity<SessionsDialog> {
        let content = cx.new(|cx| SessionsDialog::new(workspace, window, cx));
        // `onConnectSessions`: the root opens the tab on the Nexus page.
        let handle = window.window_handle();
        cx.subscribe(&content, move |_, event: &SessionsEvent, cx| {
            let event = event.clone();
            let _ = handle.update(cx, |_, window, cx| {
                if let Some(Some(root)) = window.root::<Root>() {
                    root.update(cx, |root, cx| match event {
                        SessionsEvent::Connect(id) => {
                            root.connect_profile(&id, cx);
                        }
                        SessionsEvent::OpenInExplorer(id) => root.open_in_explorer(&id, window, cx),
                    });
                }
            });
        })
        .detach();
        Self::show(&content, window, cx);
        content
    }

    /// Puts the content in its draggable frame and opens that.
    fn show(content: &Entity<SessionsDialog>, window: &mut Window, cx: &mut App) {
        let focus = content.read(cx).focus.clone();
        let dialog = cx.new(|cx| {
            DraggableDialog::new("Sessions", content.clone(), window, cx)
                .icon(IconName::DnsOutlined, None)
                .min_size(800.0, 500.0)
                .max_size(1020.0, 660.0)
        });
        open_modal(window, cx, dialog, focus);
    }

    fn new(workspace: &Workspace, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sessions = workspace.sessions();
        let settings = workspace.settings();
        let show_at_startup = lock_settings(&settings).get().show_session_dialog_at_startup;
        // `initState`: session files may have changed since the app read them.
        lock(&sessions).reload();
        // So may the groups (2026-12-21 session groups design §4.3).
        workspace.groups().lock().unwrap_or_else(|e| e.into_inner()).reload();
        let list = SessionList::new(&lock(&sessions));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search sessions... (/ or Ctrl+F)"));
        let subscription = cx.subscribe_in(&search, window, |this: &mut Self, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let query = input.read(cx).value();
                let sessions = this.sessions.clone();
                this.list.set_search(&query, &lock(&sessions));
                this.scroll.scroll_to_item(0);
                cx.notify();
            }
        });
        SessionsDialog {
            workspace: workspace.clone(),
            sessions,
            settings,
            list,
            search,
            focus: cx.focus_handle().tab_stop(true),
            footer: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            scroll: ScrollHandle::new(),
            show_at_startup,
            drop_hover: None,
            row_pressed: false,
            _subscriptions: vec![subscription],
        }
    }

    fn search_focused(&self, window: &Window, cx: &App) -> bool {
        self.search.read(cx).focus_handle(cx).is_focused(window)
    }

    fn scroll_to_selected(&mut self) {
        let sessions = self.sessions.clone();
        if let Some(i) = self.list.selected(&lock(&sessions)) {
            self.scroll.scroll_to_item(i);
        }
    }

    /// `_handleKeyEvent`, before the search box sees the key.
    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Enter and Space on a control of the footer press that control.
        if matches!(e.keystroke.key.as_str(), "enter" | "space")
            && !e.keystroke.modifiers.modified()
            && self.footer.iter().any(|f| f.is_focused(window))
        {
            return;
        }
        let in_search = self.search_focused(window, cx);
        self.list.set_search_focused(in_search);
        let k = &e.keystroke;
        let mods = Mods { ctrl: k.modifiers.control, alt: k.modifiers.alt, shift: k.modifiers.shift, meta: k.modifiers.platform };
        let had_query = !self.list.query().is_empty();
        let sessions = self.sessions.clone();
        let command = self.list.key(&k.key, mods, e.is_held, &lock(&sessions));
        let consumed = if in_search {
            let ctrl = mods.ctrl || mods.meta;
            let plain = !ctrl && !mods.alt && !mods.shift;
            // The picking keys are the list's, never the text's.
            let picking = !mods.alt
                && match k.key.as_str() {
                    "up" | "down" => ctrl != mods.shift,
                    "space" | "enter" => ctrl && !mods.shift,
                    _ => false,
                };
            matches!(k.key.as_str(), "escape" | "up" | "down") || (k.key == "enter" && plain) || picking
        } else {
            command != ListCommand::None
        };
        // Escape and opening a folder from the results end the search.
        if had_query && self.list.query().is_empty() {
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
        }
        if in_search && !self.list.search_focused() {
            window.focus(&self.focus, cx);
        }
        self.run_command(command, window, cx);
        if consumed {
            cx.stop_propagation();
        }
        cx.notify();
    }

    fn run_command(&mut self, command: ListCommand, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            ListCommand::None => {}
            ListCommand::Select(i) => self.scroll.scroll_to_item(i),
            ListCommand::Open(_) | ListCommand::Up => self.scroll_to_selected(),
            ListCommand::Connect(id) => self.connect(id, window, cx),
            ListCommand::ConnectMany(ids) => self.connect_many(ids, window, cx),
            ListCommand::DeleteMany(ids) => self.delete_many(ids, window, cx),
            ListCommand::NewSession => self.new_session(None, window, cx),
            ListCommand::Properties => self.edit_properties(window, cx),
            ListCommand::NewFolder => self.new_folder(None, window, cx),
            ListCommand::Duplicate => self.duplicate(window, cx),
            ListCommand::Copy => self.copy(false),
            ListCommand::Cut => self.copy(true),
            ListCommand::Paste => self.paste(window, cx),
            ListCommand::Delete => self.delete(window, cx),
            ListCommand::FocusSearch => {
                self.list.set_search_focused(true);
                self.search.update(cx, |s, cx| {
                    s.focus(window, cx);
                    s.select_all(window, cx);
                });
            }
            ListCommand::Close => close_modal(window, cx),
        }
    }

    fn selected_item(&self) -> Option<ItemRef> {
        match self.list.selected_row(&lock(&self.sessions))? {
            Row::Folder(id) => Some(ItemRef::Folder(id)),
            Row::Session(id) => Some(ItemRef::Session(id)),
            Row::Parent => None,
        }
    }

    /// `_copySelected` / `_cutSelected`.
    fn copy(&mut self, cut: bool) {
        // Cut, Copy, Duplicate and Properties work on one item only.
        if self.list.is_multi() {
            return;
        }
        let Some(item) = self.selected_item() else { return };
        let mut m = lock(&self.sessions);
        if cut { m.cut_item(item) } else { m.copy_item(item) }
    }

    /// `_paste`: into the folder on screen.
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sessions = self.sessions.clone();
        let result = lock(&sessions).paste_into(self.list.folder());
        if let Err(e) = result {
            report_error("Cannot paste", &e, 4, window, cx);
        }
        self.list.refresh(&lock(&sessions));
        cx.notify();
    }

    /// `_duplicateSelected`: sessions only; the copy is selected.
    fn duplicate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.is_multi() {
            return;
        }
        let Some(ItemRef::Session(id)) = self.selected_item() else { return };
        let sessions = self.sessions.clone();
        let result = lock(&sessions).duplicate_session(&id);
        match result {
            Ok(dup) => self.list.select_row(&Row::Session(dup.id), &lock(&sessions)),
            Err(e) => report_error("Cannot duplicate", &e, 4, window, cx),
        }
        self.list.refresh(&lock(&sessions));
        cx.notify();
    }

    /// `_deleteSelected`: always asks first. A multi-selection goes at once.
    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let many = self.list.selected_sessions(&lock(&self.sessions));
        if many.len() > 1 {
            return self.delete_many(many, window, cx);
        }
        let prompt = {
            let m = lock(&self.sessions);
            // Keyboard picks: the one picked session, never the cursor row.
            let row = if self.list.is_multi() { many.first().cloned().map(Row::Session) } else { self.list.selected_row(&m) };
            row.and_then(|row| delete_prompt(&row, &m))
        };
        let Some(prompt) = prompt else { return };
        let this = cx.entity().downgrade();
        let item = prompt.item.clone();
        let spec = ConfirmSpec::new(prompt.title, prompt.body)
            .confirm_label(prompt.confirm_label)
            .danger()
            .icon(IconName::DeleteOutline);
        app_confirm(window, cx, spec, move |delete, window, cx| {
            if delete {
                let _ = this.update(cx, |d, cx| d.finish_delete(&item, window, cx));
            }
        });
    }

    fn finish_delete(&mut self, item: &ItemRef, window: &mut Window, cx: &mut Context<Self>) {
        let sessions = self.sessions.clone();
        let before = session_ids(&lock(&sessions));
        let result = apply_delete(item, &mut lock(&sessions));
        if let Err(e) = result {
            report_error("Cannot delete", &e, 4, window, cx);
        }
        self.forget_in_groups(before);
        self.list.refresh(&lock(&sessions));
        cx.notify();
    }

    /// `_deleteSessions`: every session of a multi-selection after one
    /// confirmation.
    fn delete_many(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = delete_many_prompt(&ids, &lock(&self.sessions));
        let this = cx.entity().downgrade();
        let mut spec =
            ConfirmSpec::new(prompt.title, prompt.body).confirm_label("Delete").danger().icon(IconName::DeleteOutline);
        if let Some(detail) = prompt.detail {
            spec = spec.detail(detail);
        }
        app_confirm(window, cx, spec, move |delete, window, cx| {
            if delete {
                let _ = this.update(cx, |d, cx| d.finish_delete_many(&ids, window, cx));
            }
        });
    }

    fn finish_delete_many(&mut self, ids: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let sessions = self.sessions.clone();
        let before = session_ids(&lock(&sessions));
        let result = lock(&sessions).delete_sessions(ids);
        if let Err(e) = result {
            report_error("Cannot delete", &e, 4, window, cx);
        }
        self.forget_in_groups(before);
        self.list.refresh(&lock(&sessions));
        cx.notify();
    }

    /// The sessions of `before` that a delete took (of any protocol, also
    /// when it stopped part way) leave every group (design §4.4). Groups
    /// that cannot be changed now (an unreadable file) keep them: the delete
    /// is done, and ids of sessions that are gone are ignored on use.
    fn forget_in_groups(&self, before: Vec<String>) {
        let sessions: Vec<String> = {
            let m = lock(&self.sessions);
            before.into_iter().filter(|id| m.session(id).is_none()).collect()
        };
        if !sessions.is_empty() {
            let _ = self.workspace.apply_group_ops(&[GroupOp::RemoveEverywhere { sessions }]);
        }
    }

    /// Connect (Enter, double-click, menu): hand the session to the app and
    /// close the dialog (`onConnectSessions`, `onCloseDialog`).
    fn connect(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_connect(vec![id], window, cx);
    }

    /// `_connectSessions`: the sessions open in list order. More than ten
    /// ask first, since one stray Ctrl+A then Enter would otherwise start
    /// dozens of connections.
    fn connect_many(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let Some((title, message)) = open_many_prompt(ids.len()) else {
            return self.finish_connect(ids, window, cx);
        };
        let this = cx.entity().downgrade();
        let spec = ConfirmSpec::new(title, message).confirm_label("Open").icon(IconName::PlayArrow);
        app_confirm(window, cx, spec, move |open, window, cx| {
            if open {
                let _ = this.update(cx, |d, cx| d.finish_connect(ids.clone(), window, cx));
            }
        });
    }

    fn finish_connect(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        for id in ids {
            cx.emit(SessionsEvent::Connect(id));
        }
        close_modal(window, cx);
    }

    /// After the Properties dialog saved: show and select the session, and
    /// on Connect hand it to the app (`result.connectNow`).
    fn after_save(&mut self, id: String, connect: bool, window: &mut Window, cx: &mut Context<Self>) {
        let sessions = self.sessions.clone();
        self.list.select_row(&Row::Session(id.clone()), &lock(&sessions));
        self.list.refresh(&lock(&sessions));
        self.scroll_to_selected();
        if connect {
            self.connect(id, window, cx);
        }
        cx.notify();
    }

    fn properties_saved(&self, cx: &mut Context<Self>) -> impl Fn(SessionProfile, bool, &mut Window, &mut App) + 'static {
        let this = cx.entity().downgrade();
        move |profile, connect, window, cx| {
            let _ = this.update(cx, |d, cx| d.after_save(profile.id, connect, window, cx));
        }
    }

    /// `_createNewSession`: in `target`, else the selected folder, else the
    /// folder on screen.
    fn new_session(&mut self, target: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let parent = target.or_else(|| match self.selected_item() {
            Some(ItemRef::Folder(id)) => Some(id),
            _ => None,
        });
        let parent = parent.or_else(|| self.list.folder().map(str::to_string));
        let on_saved = self.properties_saved(cx);
        PropertiesDialog::open_for(self.sessions.clone(), None, parent, on_saved, window, cx);
    }

    /// The Properties dialog of session `id`; saving it comes back to
    /// `after_save`.
    fn open_properties(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<PropertiesDialog>> {
        let on_saved = self.properties_saved(cx);
        PropertiesDialog::open_for(self.sessions.clone(), Some(id), None, on_saved, window, cx)
    }

    /// `_editSelectedProperties`: the Properties dialog for a session, the
    /// Folder Properties dialog for a folder.
    fn edit_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.is_multi() {
            return;
        }
        match self.selected_item() {
            Some(ItemRef::Session(id)) => {
                self.open_properties(id, window, cx);
            }
            Some(ItemRef::Folder(id)) => {
                let Some(folder) = lock(&self.sessions).folders().iter().find(|f| f.id == id).cloned() else { return };
                let this = cx.entity().downgrade();
                let form = FolderForm::properties(&folder.name, &folder.description);
                let (sessions, parent, except) = (self.sessions.clone(), folder.parent_id.clone(), Some(folder.id.clone()));
                FolderDialog::open(form, sessions, parent, except, window, cx, move |name, description, window, cx| {
                    let _ = this.update(cx, |d, cx| {
                        let mut updated = folder.clone();
                        updated.name = name;
                        updated.description = description;
                        let result = lock(&d.sessions).update_folder(updated);
                        if let Err(e) = result {
                            report_error("Cannot save the folder", &e, 4, window, cx);
                        }
                        let sessions = d.sessions.clone();
                        d.list.refresh(&lock(&sessions));
                        cx.notify();
                    });
                });
            }
            None => {}
        }
    }

    /// `_changeFolderCredentials`: one username and/or password for the
    /// sessions inside the folder, then a toast with how many changed.
    fn change_credentials(&mut self, folder_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = lock(&self.sessions).folders().iter().find(|f| f.id == folder_id).map(|f| f.name.clone()) else {
            return;
        };
        let this = cx.entity().downgrade();
        ChangeCredentialsDialog::open(self.sessions.clone(), folder_id, window, cx, move |changed, window, cx| {
            // None when the folder refused every file: the warning line
            // above the table says so.
            if changed > 0 {
                toast(format!("Updated {changed} session(s) in \"{name}\""), ToastKind::Success, 4, window, cx);
            }
            let _ = this.update(cx, |d, cx| {
                let sessions = d.sessions.clone();
                d.list.refresh(&lock(&sessions));
                cx.notify();
            });
        });
    }

    /// `_createNewFolder`: in `parent`, else the selected folder, else the
    /// folder on screen.
    fn new_folder(&mut self, parent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let parent = parent.or_else(|| match self.selected_item() {
            Some(ItemRef::Folder(id)) => Some(id),
            _ => None,
        });
        let parent = parent.or_else(|| self.list.folder().map(str::to_string));
        let this = cx.entity().downgrade();
        let (sessions, at) = (self.sessions.clone(), parent.clone());
        FolderDialog::open(FolderForm::create(), sessions, at, None, window, cx, move |name, description, window, cx| {
            let _ = this.update(cx, |d, cx| {
                let sessions = d.sessions.clone();
                let result = lock(&sessions).create_folder(parent.as_deref(), &name, &description);
                match result {
                    Ok(f) => d.list.select_row(&Row::Folder(f.id), &lock(&sessions)),
                    Err(e) => report_error("Cannot create the folder", &e, 4, window, cx),
                }
                d.list.refresh(&lock(&sessions));
                cx.notify();
            });
        });
    }

    /// `_handleDrop`.
    fn drop_on(&mut self, target: &DropTarget, payload: &DragPayload, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_hover = None;
        cx.notify();
        let sessions = self.sessions.clone();
        let mut m = lock(&sessions);
        let Some(dest) = drop_destination(target, payload, self.list.folder(), &m) else { return };
        if payload.parent_id == dest {
            return;
        }
        let result = match &payload.row {
            Row::Session(id) => m.move_session(id, dest.as_deref()),
            Row::Folder(id) => m.move_folder(id, dest.as_deref()),
            Row::Parent => Ok(()),
        };
        let target_name = match &dest {
            None => "Root (All Sessions)".to_string(),
            Some(id) => m.folders().iter().find(|f| f.id == *id).map(|f| f.name.clone()).unwrap_or_else(|| "Folder".into()),
        };
        self.list.refresh(&m);
        drop(m);
        match result {
            Ok(()) => toast(format!("Moved \"{}\" to {target_name}", payload.name), ToastKind::Info, 2, window, cx),
            Err(e) => report_error("Failed to move", &e, 3, window, cx),
        }
    }

    /// Tracks which accepting target the dragged row is over, for the
    /// `(Drop here)` labels.
    fn on_drag_over(&mut self, target: &DropTarget, e: &DragMoveEvent<DragPayload>, cx: &mut Context<Self>) {
        let payload = e.drag(cx).clone();
        let inside = e.bounds.contains(&e.event.position);
        let accepts = inside && drop_destination(target, &payload, self.list.folder(), &lock(&self.sessions)).is_some();
        if accepts {
            if self.drop_hover.as_ref() != Some(target) {
                self.drop_hover = Some(target.clone());
                cx.notify();
            }
        } else if self.drop_hover.as_ref() == Some(target) {
            self.drop_hover = None;
            cx.notify();
        }
    }

    fn set_show_at_startup(&mut self, value: bool, cx: &mut Context<Self>) {
        self.show_at_startup = value;
        let store = self.settings.clone();
        cx.background_executor()
            .spawn(async move {
                // A store that failed to load is read-only; its banner says so.
                let _ = SettingsStore::update_blocking(&store, move |s| s.show_session_dialog_at_startup = value);
            })
            .detach();
        cx.notify();
    }

    fn row_mouse_down(&mut self, row: &Row, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Not `stop_propagation`: the row's own drag detection must still
        // see the press. The list's handler skips this one instead.
        self.row_pressed = true;
        // A press on a session gives the keys back to the list, e.g. for
        // Ctrl+A after a search.
        if !self.search_focused(window, cx) || matches!(row, Row::Session(_)) {
            window.focus(&self.focus, cx);
        }
        let (ctrl, shift) = (e.modifiers.control || e.modifiers.platform, e.modifiers.shift);
        // `_modifiedClick`: Ctrl or Shift on a session only selects, also on
        // the second press of a double click.
        let modified = (ctrl || shift) && matches!(row, Row::Session(_));
        let sessions = self.sessions.clone();
        let m = lock(&sessions);
        if e.click_count >= 2 && !modified {
            match row {
                Row::Parent => self.list.go_up(&m),
                Row::Folder(id) => self.list.open_folder(Some(id.clone()), &m),
                Row::Session(id) => {
                    let id = id.clone();
                    drop(m);
                    self.connect(id, window, cx);
                    return;
                }
            }
        } else {
            self.list.click(row, ctrl, shift, &m);
        }
        cx.notify();
    }

    /// `toolbar` is the `New` button's menu, which keeps icons and has the
    /// shortcut in the label; right-click menus are plain rows with a
    /// shortcut column.
    fn menu_items(&self, kinds: Vec<MenuEntryKind>, row: Option<Row>, toolbar: bool, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let this = cx.entity().downgrade();
        let multi = self.list.is_multi();
        // A local session has no node to browse (Dart ignores the click).
        let local = match &row {
            Some(Row::Session(id)) => lock(&self.sessions).session(id).is_some_and(|s| s.is_local()),
            _ => false,
        };
        kinds
            .into_iter()
            .map(|kind| match kind {
                MenuEntryKind::Divider => MenuItem::Divider,
                _ => {
                    let this = this.clone();
                    let row = row.clone();
                    MenuItem::Action {
                        label: if toolbar { kind.toolbar_label() } else { kind.label() }.into(),
                        icon: kind.toolbar_icon().filter(|_| toolbar).map(IconName::file_path),
                        shortcut: kind.shortcut().filter(|_| !toolbar),
                        enabled: !(multi && kind.single_only() || local && kind == MenuEntryKind::OpenInFileExplorer),
                        danger: kind.is_danger(),
                        on_click: Rc::new(move |window, cx| {
                            let _ = this.update(cx, |d, cx| d.run_menu(kind, row.as_ref(), window, cx));
                        }),
                    }
                }
            })
            .collect()
    }

    fn run_menu(&mut self, kind: MenuEntryKind, row: Option<&Row>, window: &mut Window, cx: &mut Context<Self>) {
        let folder = match row {
            Some(Row::Folder(id)) => Some(id.clone()),
            _ => None,
        };
        match kind {
            MenuEntryKind::OpenFolder => {
                if let Some(id) = folder {
                    let sessions = self.sessions.clone();
                    self.list.open_folder(Some(id), &lock(&sessions));
                }
            }
            MenuEntryKind::Connect => {
                if let Some(Row::Session(id)) = row {
                    // `single ? [session] : targets`.
                    let ids = self.list.selected_sessions(&lock(&self.sessions));
                    if ids.len() > 1 {
                        self.connect_many(ids, window, cx);
                    } else {
                        self.connect(id.clone(), window, cx);
                    }
                    return;
                }
            }
            MenuEntryKind::OpenInFileExplorer => {
                if let Some(Row::Session(id)) = row {
                    cx.emit(SessionsEvent::OpenInExplorer(id.clone()));
                    close_modal(window, cx);
                }
            }
            MenuEntryKind::NewSession => self.new_session(None, window, cx),
            MenuEntryKind::NewSessionHere => self.new_session(folder, window, cx),
            MenuEntryKind::Properties | MenuEntryKind::RenameProperties => self.edit_properties(window, cx),
            MenuEntryKind::NewSubfolder => self.new_folder(folder, window, cx),
            MenuEntryKind::NewFolder => self.new_folder(None, window, cx),
            MenuEntryKind::Cut => self.copy(true),
            MenuEntryKind::Copy => self.copy(false),
            MenuEntryKind::Paste => self.paste(window, cx),
            MenuEntryKind::Duplicate => self.duplicate(window, cx),
            MenuEntryKind::Delete => self.delete(window, cx),
            MenuEntryKind::ChangeCredentials => {
                if let Some(id) = folder {
                    self.change_credentials(id, window, cx);
                }
            }
            // Not offered until their tasks (see `menus::is_wired`).
            _ => {}
        }
        cx.notify();
    }

    fn show_menu(&mut self, target: MenuTarget, row: Option<Row>, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let has_clipboard = lock(&self.sessions).has_clipboard();
        let mut items = self.menu_items(wired_only(menu_for(target, has_clipboard)), row.clone(), false, cx);
        // `Add to group…` for the session or the whole selection, before the
        // first divider (not a Dart entry: 2026-12-21 session groups design).
        if let Some(Row::Session(id)) = &row {
            let mut picked = self.list.selected_sessions(&lock(&self.sessions));
            if picked.is_empty() {
                picked.push(id.clone());
            }
            if let Some(entry) = add_to_group_entry(&self.workspace, picked, position) {
                let at = items.iter().position(|i| matches!(i, MenuItem::Divider)).unwrap_or(items.len());
                items.insert(at, entry);
            }
        }
        show_popup_menu(window, cx, position, items);
    }

    fn row_context_menu(&mut self, row: &Row, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let target = match row {
            Row::Folder(_) => MenuTarget::Folder,
            Row::Session(_) => MenuTarget::Session,
            // The `..` row has no menu of its own: the list's empty-area menu shows.
            Row::Parent => return,
        };
        cx.stop_propagation();
        let sessions = self.sessions.clone();
        self.list.context_click(row, &lock(&sessions));
        self.show_menu(target, Some(row.clone()), e.position, window, cx);
        cx.notify();
    }
}

fn lock_settings(settings: &Arc<Mutex<SettingsStore>>) -> MutexGuard<'_, SettingsStore> {
    settings.lock().unwrap_or_else(|e| e.into_inner())
}

/// One table cell with its flex weight.
fn cell(weight: f32, text: impl Into<SharedString>, size: f32, color: Rgba8) -> Div {
    div()
        .w(relative(weight / WEIGHTS.iter().sum::<f32>()))
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(size))
        .text_color(color.hsla())
        .child(text.into())
}

/// `_buildToolbarIcon`: a 30 x 30 icon button, `textSecondary`, the
/// primary text colour on hover, muted at 0.35 when disabled.
fn tool_icon(id: &'static str, icon: IconName, tooltip: &'static str, enabled: bool, p: &AppPalette) -> Stateful<Div> {
    let ink = p.primary_text();
    let color = if enabled { p.text } else { p.muted().with_alpha(0.35) };
    div()
        .id(id)
        .group(id)
        .debug_selector(|| id.to_string())
        .size(px(30.0))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .tooltip(dart_tooltip(tooltip))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(ink.with_alpha(0.06).hsla())))
        .child(
            svg()
                .path(icon.path())
                .size(px(16.0))
                .text_color(color.hsla())
                .when(enabled, |s| s.group_hover(id, |s| s.text_color(ink.hsla()))),
        )
}

/// The row being dragged, under the pointer (`_buildDragFeedback`).
struct DragPreview {
    name: SharedString,
    icon: IconName,
    color: Rgba8,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        div()
            .px(px(10.0))
            .py(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .rounded(px(4.0))
            .bg(p.surface_secondary().hsla())
            .border(px(1.5))
            .border_color(p.primary.hsla())
            .shadow(vec![BoxShadow {
                color: Rgba8 { r: 0, g: 0, b: 0, a: 0x8A }.hsla(),
                offset: point(px(0.0), px(4.0)),
                blur_radius: px(10.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .child(svg().path(self.icon.path()).size(px(16.0)).text_color(self.color.hsla()))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(p.primary_text().hsla())
                    .child(self.name.clone()),
            )
    }
}

impl SessionsDialog {
    fn render_toolbar(&self, selected: Option<&Row>, has_clipboard: bool, p: &AppPalette, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let any = matches!(selected, Some(Row::Folder(_) | Row::Session(_)));
        // Cut, Copy, Duplicate and Properties work on one item only.
        let single = !self.list.is_multi();
        let (one, session) = (any && single, single && matches!(selected, Some(Row::Session(_))));
        let primary = p.primary;
        let new_button = div()
            .id("sessions-new")
            .px(px(10.0))
            .py(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .rounded(px(4.0))
            .bg(primary.with_alpha(0.15).hsla())
            .border_1()
            .border_color(primary.with_alpha(0.3).hsla())
            .cursor_pointer()
            .tooltip(dart_tooltip("New Item"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let items = this.menu_items(wired_only(new_menu()), None, true, cx);
                    show_popup_menu(window, cx, e.position, items);
                }),
            )
            .child(svg().path(IconName::Add.path()).size(px(16.0)).text_color(primary.hsla()))
            .child(
                div()
                    .ml(px(4.0))
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(primary.hsla())
                    .child("New"),
            )
            .child(svg().path(IconName::ArrowDropDown.path()).size(px(16.0)).text_color(primary.hsla()));

        let query_empty = self.list.query().is_empty();
        let search_focused = self.search_focused(window, cx);
        let search = div()
            .w(px(240.0))
            .h(px(32.0))
            .flex()
            .flex_row()
            .items_center()
            .rounded(px(4.0))
            .border_1()
            .border_color(if search_focused { p.primary } else { p.input_outline() }.hsla())
            .child(div().w(px(36.0)).flex().justify_center().child(svg().path(IconName::Search.path()).size(px(16.0)).text_color(p.text.hsla())))
            .child(div().flex_1().min_w_0().text_size(px(12.0)).child(Input::new(&self.search).appearance(false).bordered(false).focus_bordered(false)))
            .when(!query_empty, |d| {
                d.child(
                    div()
                        .id("sessions-search-clear")
                        .size(px(32.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.search.update(cx, |s, cx| s.set_value("", window, cx));
                            let sessions = this.sessions.clone();
                            this.list.clear_search(&lock(&sessions));
                            cx.notify();
                        }))
                        .child(svg().path(IconName::Clear.path()).size(px(14.0)).text_color(p.text.hsla())),
                )
            });

        let on = |this: &mut Self, cmd: ListCommand, window: &mut Window, cx: &mut Context<Self>| this.run_command(cmd, window, cx);
        div()
            .px(px(12.0))
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .bg(p.surface_secondary().hsla())
            .border_b_1()
            .border_color(p.input_border.hsla())
            .child(new_button)
            .child(div().w(px(8.0)))
            .child(tool_icon("sessions-cut", IconName::ContentCut, "Cut (Ctrl+X)", one, p).when(one, |d| {
                d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on(this, ListCommand::Cut, window, cx)))
            }))
            .child(tool_icon("sessions-copy", IconName::CopyOutlined, "Copy (Ctrl+C)", one, p).when(one, |d| {
                d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on(this, ListCommand::Copy, window, cx)))
            }))
            .child(tool_icon("sessions-duplicate", IconName::FileCopyOutlined, "Duplicate (Ctrl+D)", session, p).when(session, |d| {
                d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on(this, ListCommand::Duplicate, window, cx)))
            }))
            .child(tool_icon("sessions-paste", IconName::PasteOutlined, "Paste (Ctrl+V)", has_clipboard, p).when(has_clipboard, |d| {
                d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on(this, ListCommand::Paste, window, cx)))
            }))
            .child(tool_icon("sessions-delete", IconName::DeleteOutline, "Delete (Del)", any, p).when(any, |d| {
                d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on(this, ListCommand::Delete, window, cx)))
            }))
            .child(div().w(px(8.0)))
            .child(div().w(px(1.0)).h(px(20.0)).bg(p.input_border.hsla()))
            .child(div().w(px(8.0)))
            .child(tool_icon("sessions-properties", IconName::Tune, "Properties (Alt+Enter)", one, p).when(one, |d| {
                d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on(this, ListCommand::Properties, window, cx)))
            }))
            .child(div().flex_1())
            .child(search)
    }

    /// A drop target's handlers: the hover tracking and the drop.
    fn drop_handlers(&self, element: Stateful<Div>, target: DropTarget, cx: &mut Context<Self>) -> Stateful<Div> {
        let over = target.clone();
        element
            .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<DragPayload>, _, cx| this.on_drag_over(&over, e, cx)))
            .on_drop(cx.listener(move |this, payload: &DragPayload, window, cx| this.drop_on(&target, payload, window, cx)))
    }

    fn render_breadcrumb(&self, m: &SessionManager, p: &AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let current = self.list.folder().map(str::to_string);
        let crumb = |id: &'static str, n: usize, label: String, active: bool, p: &AppPalette| {
            let hovered_style = active;
            div()
                .id((id, n))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .text_size(px(12.0))
                .when(hovered_style, |d| d.font_weight(gpui::FontWeight::BOLD).text_color(p.primary.hsla()))
                .when(!hovered_style, |d| d.text_color(p.text.hsla()))
                .child(label)
        };
        let drop_style = |d: Stateful<Div>, hovered: bool, p: &AppPalette| {
            d.when(hovered, |d| d.bg(p.primary.with_alpha(0.25).hsla()).border(px(1.5)).border_color(p.primary.hsla()))
        };

        let root_hover = self.drop_hover == Some(DropTarget::Root);
        let root_label = if root_hover { "All Sessions (Drop to move to Root)" } else { "All Sessions" };
        let root_crumb = drop_style(crumb("crumb-root", 0, root_label.into(), current.is_none() || root_hover, p), root_hover, p)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                let sessions = this.sessions.clone();
                this.list.open_folder(None, &lock(&sessions));
                cx.notify();
            }));
        let mut bar = div()
            .px(px(12.0))
            .py(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .bg(p.surface.hsla())
            .border_b_1()
            .border_color(p.input_border.hsla())
            .child(self.drop_handlers(root_crumb, DropTarget::Root, cx));
        for (n, f) in m.breadcrumb(current.as_deref()).into_iter().enumerate() {
            let target = DropTarget::Crumb(f.id.clone());
            let hovered = self.drop_hover.as_ref() == Some(&target);
            let label = if hovered { format!("{} (Drop here)", f.name) } else { f.name.clone() };
            let active = current.as_deref() == Some(f.id.as_str()) || hovered;
            let id = f.id.clone();
            let element = drop_style(crumb("crumb", n, label, active, p), hovered, p).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let sessions = this.sessions.clone();
                this.list.open_folder(Some(id.clone()), &lock(&sessions));
                cx.notify();
            }));
            bar = bar
                .child(div().px(px(6.0)).child(svg().path(IconName::ChevronRight.path()).size(px(14.0)).text_color(p.muted().hsla())))
                .child(self.drop_handlers(element, target, cx));
        }

        let up_hover = self.drop_hover == Some(DropTarget::Up);
        let can_go_up = current.is_some();
        let up_color = if up_hover {
            p.primary
        } else if can_go_up {
            p.text
        } else {
            p.muted().with_alpha(0.35)
        };
        let up = div()
            .id("sessions-up")
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.0))
            .tooltip(dart_tooltip(if up_hover { "Drop to move up one folder" } else { "Up one folder" }))
            .when(up_hover, |d| d.bg(p.primary.with_alpha(0.3).hsla()).border(px(1.5)).border_color(p.primary.hsla()))
            .when(can_go_up, |d| {
                d.cursor_pointer().on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let sessions = this.sessions.clone();
                    this.list.go_up(&lock(&sessions));
                    cx.notify();
                }))
            })
            .child(svg().path(IconName::ArrowUpward.path()).size(px(16.0)).text_color(up_color.hsla()));
        let refresh = div()
            .id("sessions-refresh")
            .cursor_pointer()
            .tooltip(dart_tooltip("Refresh"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                let sessions = this.sessions.clone();
                this.list.refresh(&lock(&sessions));
                cx.notify();
            }))
            .child(svg().path(IconName::Refresh.path()).size(px(16.0)).text_color(p.text.hsla()));
        bar.child(div().flex_1())
            .child(self.drop_handlers(up, DropTarget::Up, cx))
            .child(div().w(px(12.0)))
            .child(refresh)
    }

    fn render_header(p: &AppPalette) -> impl IntoElement {
        div()
            .h(px(32.0))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .bg(p.surface_secondary().hsla())
            .border_b_1()
            .border_color(p.input_border.hsla())
            .child(div().w(px(32.0)).flex_shrink_0())
            .child(
                div().flex_1().min_w_0().flex().flex_row().children(
                    COLUMNS.iter().zip(WEIGHTS).map(|(name, w)| cell(w, *name, 11.0, p.text).font_weight(gpui::FontWeight::BOLD)),
                ),
            )
    }

    fn render_row(&self, i: usize, row: &Row, selected: bool, m: &SessionManager, p: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let values = column_values(row, m);
        let folder_yellow = p.adaptive(FOLDER_YELLOW);
        let (target, hovered) = match row {
            Row::Parent => (Some(DropTarget::Parent), self.drop_hover == Some(DropTarget::Parent)),
            Row::Folder(id) => {
                let t = DropTarget::Folder(id.clone());
                let h = self.drop_hover.as_ref() == Some(&t);
                (Some(t), h)
            }
            Row::Session(_) => (None, false),
        };
        let session = match row {
            Row::Session(id) => m.session(id),
            _ => None,
        };
        let local = session.is_some_and(|s| s.protocol == SessionProtocol::Local);
        let (icon, icon_color) = match row {
            Row::Parent if hovered => (IconName::DriveFolderUpload, p.primary),
            Row::Parent => (IconName::ArrowUpward, folder_yellow),
            Row::Folder(_) => (IconName::Folder, folder_yellow),
            Row::Session(_) if local => (IconName::Terminal, p.adaptive(LOCAL_BLUE)),
            Row::Session(_) => (IconName::CloudQueue, p.adaptive(SSH_ORANGE)),
        };
        let [name, host, user, protocol, port, route, description, modified] = values;
        let muted = p.muted();
        let cells: Vec<Div> = match row {
            Row::Parent => {
                let parent = self.list.parent_name(m);
                let label = if hovered { format!(".. [Drop here to move to {parent}]") } else { name };
                vec![
                    cell(3.0, label, 12.0, if hovered { p.primary } else { p.text }).font_weight(gpui::FontWeight::BOLD),
                    cell(2.0, host, 12.0, muted),
                    cell(2.0, user, 12.0, muted),
                    cell(1.0, protocol, 12.0, muted),
                    cell(1.0, port, 12.0, muted),
                    cell(2.0, route, 12.0, muted),
                    cell(3.0, format!("Up to {parent}"), 11.0, muted).italic(),
                    cell(2.0, modified, 11.0, muted),
                ]
            }
            Row::Folder(_) => vec![
                cell(3.0, name, 12.0, p.primary_text()).font_weight(gpui::FontWeight::SEMIBOLD),
                cell(2.0, host, 12.0, muted),
                cell(2.0, user, 12.0, muted),
                cell(1.0, protocol, 12.0, muted),
                cell(1.0, port, 12.0, muted),
                cell(2.0, route, 12.0, muted),
                cell(3.0, description, 11.0, p.text),
                cell(2.0, modified, 11.0, muted),
            ],
            Row::Session(_) => vec![
                cell(3.0, name, 12.0, p.primary_text()),
                cell(2.0, host, 12.0, p.text),
                cell(2.0, user, 12.0, p.text),
                cell(1.0, protocol, 11.0, p.primary).font_weight(gpui::FontWeight::BOLD),
                cell(1.0, port, 12.0, p.text),
                cell(2.0, route, 11.0, muted),
                cell(3.0, description, 11.0, p.text),
                cell(2.0, modified, 11.0, muted),
            ],
        };

        let background = if hovered {
            Some(p.primary.with_alpha(0.25))
        } else if selected {
            Some(p.primary.with_alpha(0.15))
        } else {
            None
        };
        let down_row = row.clone();
        let menu_row = row.clone();
        let mut element = div()
            .id(("session-row", i))
            .h(px(ROW_HEIGHT))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .border_b(px(0.5))
            .border_color(p.input_border.hsla())
            .when_some(background, |d, bg| d.bg(bg.hsla()))
            .when(hovered, |d| d.border(px(1.5)).border_color(p.primary.hsla()))
            // The keyboard cursor outside the picks (Ctrl+Arrow).
            .when(!hovered && self.list.is_cursor_only(row), |d| d.border_1().border_color(p.primary.hsla()))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.row_mouse_down(&down_row, e, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.row_context_menu(&menu_row, e, window, cx)))
            .child(div().w(px(8.0)).flex_shrink_0())
            .child(svg().path(icon.path()).size(px(16.0)).flex_shrink_0().text_color(icon_color.hsla()))
            .child(div().w(px(8.0)).flex_shrink_0())
            .child(div().flex_1().min_w_0().flex().flex_row().items_center().children(cells));
        // A multi-selection is not moved by dragging one of its rows: no
        // session can be dragged while there is one.
        let draggable = match row {
            Row::Parent => false,
            Row::Session(_) => !self.list.is_multi(),
            Row::Folder(_) => true,
        };
        if draggable {
            let payload = DragPayload {
                row: row.clone(),
                name: match row {
                    Row::Folder(id) => m.folders().iter().find(|f| f.id == *id).map(|f| f.name.clone()).unwrap_or_default(),
                    _ => session.map(|s| s.name.clone()).unwrap_or_default(),
                },
                parent_id: match row {
                    Row::Folder(id) => parent_of(m, id),
                    _ => session.and_then(|s| s.parent_id.clone()),
                },
            };
            element = element.on_drag(payload, move |payload, _, _, cx| {
                cx.new(|_| DragPreview { name: payload.name.clone().into(), icon, color: icon_color })
            });
        }
        match target {
            Some(target) => self.drop_handlers(element, target, cx).into_any_element(),
            None => element.into_any_element(),
        }
    }

    fn render_footer(&self, selected: Vec<String>, p: &AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let checked = self.show_at_startup;
        let check = div()
            .size(px(16.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.0))
            .border(px(1.2))
            .border_color(if checked { p.primary } else { p.muted() }.hsla())
            .when(checked, |d| {
                d.bg(p.primary.hsla())
                    .child(svg().path(IconName::Check.path()).size(px(12.0)).text_color(p.background.hsla()))
            });
        div()
            .px(px(16.0))
            .py(px(10.0))
            .flex()
            .flex_row()
            .items_center()
            .bg(p.surface_secondary().hsla())
            .border_t_1()
            .border_color(p.input_border.hsla())
            .child(key_stop(
                "sessions-startup",
                div()
                    .id("sessions-startup")
                    .px(px(4.0))
                    .py(px(6.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_show_at_startup(!checked, cx)))
                    .child(check)
                    .child(div().ml(px(8.0)).mr(px(2.0)).text_size(px(12.0)).text_color(p.text.hsla()).child("Show this dialog box at startup")),
            ).focus(&self.footer[0]))
            .child(div().flex_1())
            .when(selected.len() > 1, |d| {
                d.child(
                    div()
                        .debug_selector(|| "sessions-selected-count".to_string())
                        .mr(px(12.0))
                        .text_size(px(12.0))
                        .text_color(p.muted().hsla())
                        .child(format!("{} selected", selected.len())),
                )
            })
            // `AppDialogButton`s, 10 px apart; Connect opens the whole selection
            // and needs at least one session.
            .child({
                let this = cx.entity().downgrade();
                let enabled = !selected.is_empty();
                app_button("sessions-connect", "Connect", move |window, cx| {
                    let ids = selected.clone();
                    let _ = this.update(cx, |d, cx| d.connect_many(ids, window, cx));
                })
                .primary()
                .focus(&self.footer[1])
                .enabled(enabled)
            })
            .child(div().w(px(10.0)).flex_none())
            .child(app_button("sessions-close", "Close", close_modal).focus(&self.footer[2]))
    }
}

/// `_buildStorageWarning`: 12 px in the error colour with 12 x 6 padding,
/// one line per problem.
fn render_storage_warning(warning: &str, p: &AppPalette) -> Div {
    div()
        .debug_selector(|| "sessions-storage-warning".to_string())
        .flex_none()
        .px(px(12.0))
        .py(px(6.0))
        .flex()
        .flex_col()
        .text_size(px(12.0))
        .text_color(p.error.hsla())
        .children(warning.lines().map(|line| div().child(SharedString::from(line.to_string()))))
}

impl Render for SessionsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        if !cx.has_active_drag() {
            self.drop_hover = None;
        }
        let sessions = self.sessions.clone();
        let mut m = lock(&sessions);
        // `_buildStorageWarning`: what is on screen counts as seen.
        let warning = m.storage_warning();
        if warning.is_some() {
            m.mark_warning_seen();
        }
        let rows = self.list.rows(&m);
        let selected = self.list.selected(&m);
        let selected_row = selected.map(|i| rows[i].clone());
        let toolbar = self.render_toolbar(selected_row.as_ref(), m.has_clipboard(), p, window, cx);
        let breadcrumb = self.render_breadcrumb(&m, p, cx);
        let row_elements: Vec<AnyElement> =
            rows.iter().enumerate().map(|(i, row)| self.render_row(i, row, self.list.highlights(row), &m, p, cx)).collect();
        let selected_sessions = self.list.selected_sessions(&m);
        drop(m);
        let footer = self.render_footer(selected_sessions, p, cx);

        div()
            .id("sessions-dialog")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(p.surface.hsla())
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.on_key(e, window, cx)))
            .child(toolbar)
            .child(breadcrumb)
            .children(warning.map(|warning| render_storage_warning(&warning, p)))
            .child(Self::render_header(p))
            .child(
                div()
                    .id("sessions-rows")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            if !std::mem::take(&mut this.row_pressed) && this.search_focused(window, cx) {
                                window.focus(&this.focus, cx);
                                cx.notify();
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_menu(MenuTarget::Empty, None, e.position, window, cx);
                        }),
                    )
                    .children(row_elements),
            )
            .child(footer)
    }
}

/// The texts of the folder dialog (`_showFolderDialog`), which Dart opens
/// for a new folder and for a folder's properties.
struct FolderForm {
    title: &'static str,
    icon: IconName,
    description_label: &'static str,
    confirm: &'static str,
    name: String,
    description: String,
}

impl FolderForm {
    /// `_createNewFolder`: `Create New Folder`, `Folder Name` holding
    /// `New Folder`, `Description (optional)`, Cancel and Create.
    fn create() -> Self {
        FolderForm {
            title: "Create New Folder",
            icon: IconName::CreateNewFolderOutlined,
            description_label: "Description (optional)",
            confirm: "Create",
            name: "New Folder".into(),
            description: String::new(),
        }
    }

    /// `_editSelectedProperties` on a folder: `Folder Properties`, the
    /// folder's name and `Description`, Cancel and Save.
    fn properties(name: &str, description: &str) -> Self {
        FolderForm {
            title: "Folder Properties",
            icon: IconName::FolderOutlined,
            description_label: "Description",
            confirm: "Save",
            name: name.into(),
            description: description.into(),
        }
    }
}

/// `_showFolderDialog` on the shared dialog frame: a folder's name and
/// description. A name the sessions folder cannot take shows as an error
/// line and the dialog stays open.
struct FolderDialog {
    title: &'static str,
    icon: IconName,
    description_label: &'static str,
    confirm_label: &'static str,
    name: Entity<InputState>,
    description: Entity<InputState>,
    sessions: Arc<Mutex<SessionManager>>,
    /// The folder the name has to be free in, and the folder that may keep
    /// its own name.
    parent: Option<String>,
    except: Option<String>,
    error: Option<String>,
    on_confirm: OnConfirm,
    _subscriptions: Vec<Subscription>,
}

/// Called with the trimmed name and description.
type OnConfirm = Rc<dyn Fn(String, String, &mut Window, &mut App)>;

impl FolderDialog {
    fn open(
        form: FolderForm,
        sessions: Arc<Mutex<SessionManager>>,
        parent: Option<String>,
        except: Option<String>,
        window: &mut Window,
        cx: &mut App,
        on_confirm: impl Fn(String, String, &mut Window, &mut App) + 'static,
    ) -> Entity<FolderDialog> {
        let FolderForm { title, icon, description_label, confirm, name, description } = form;
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let description = cx.new(|cx| InputState::new(window, cx).default_value(description));
        let focus = name.read(cx).focus_handle(cx);
        let on_confirm: OnConfirm = Rc::new(on_confirm);
        let view = cx.new(|cx| {
            // `onSubmitted`: Enter in either field confirms.
            let enter = |this: &mut FolderDialog,
                         _: &Entity<InputState>,
                         event: &InputEvent,
                         window: &mut Window,
                         cx: &mut Context<FolderDialog>| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.confirm(window, cx);
                }
            };
            let subscriptions = vec![cx.subscribe_in(&name, window, enter), cx.subscribe_in(&description, window, enter)];
            FolderDialog {
                title,
                icon,
                description_label,
                confirm_label: confirm,
                name,
                description,
                sessions,
                parent,
                except,
                error: None,
                on_confirm,
                _subscriptions: subscriptions,
            }
        });
        open_modal(window, cx, view.clone(), focus);
        view
    }

    /// Dart's `confirm`: an empty name does nothing, a refused one stays on
    /// screen with the reason, a usable one closes the dialog.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let problem = lock(&self.sessions).name_problem(&name, self.parent.as_deref(), true, self.except.as_deref());
        if let Some(problem) = problem {
            self.error = Some(problem);
            cx.notify();
            return;
        }
        let description = self.description.read(cx).value().trim().to_string();
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
        (self.on_confirm)(name, description, window, cx);
    }
}

fn field_label(text: &'static str, p: &AppPalette) -> Div {
    div().mb(px(4.0)).text_size(px(12.0)).text_color(p.text.hsla()).child(text)
}

impl Render for FolderDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let content = div()
            .flex()
            .flex_col()
            .child(field_label("Folder Name", p))
            .child(text_field(&self.name).dialog_style())
            .child(div().mt(px(10.0)).child(field_label(self.description_label, p)))
            .child(text_field(&self.description).dialog_style())
            .when_some(self.error.clone(), |d, error| {
                d.child(
                    div()
                        .debug_selector(|| "folder-dialog-error".to_string())
                        .mt(px(10.0))
                        .text_size(px(12.0))
                        .text_color(p.error.hsla())
                        .child(error),
                )
            });
        let view: AnyView = cx.entity().into();
        let this = cx.entity();
        let cancel = app_button("folder-dialog-cancel", "Cancel", move |window, cx| close_modal_view(window, cx, &view));
        let confirm = app_button("folder-dialog-confirm", self.confirm_label, move |window, cx| {
            this.update(cx, |dialog, cx| dialog.confirm(window, cx));
        })
        .primary();
        let header = AppDialogSpec { title: self.title.into(), icon: self.icon, danger: false, width: DIALOG_WIDTH };
        dialog_layer(app_dialog(header, content, vec![cancel.into_any_element(), confirm.into_any_element()], None, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::sessions::model::{JumpHostMode, SessionProfile};

    fn ssh(id: &str, name: &str) -> SessionProfile {
        let mut p = SessionProfile::new(id.into(), name.into(), chrono::Local::now().naive_local());
        p.protocol = SessionProtocol::Ssh;
        p.host = format!("{id}.example");
        p
    }

    fn manager() -> (tempfile::TempDir, SessionManager) {
        let dir = tempfile::tempdir().unwrap();
        let m = SessionManager::load(dir.path().join("sessions.json"));
        (dir, m)
    }

    #[test]
    fn deleting_a_jump_host_resets_dependants() {
        let (_dir, mut m) = manager();
        m.create_session(ssh("a", "A")).unwrap();
        let mut b = ssh("b", "B");
        b.jump_host_mode = JumpHostMode::ExistingSession;
        b.jump_session_id = Some("a".into());
        m.create_session(b).unwrap();

        let prompt = delete_prompt(&Row::Session("a".into()), &m).unwrap();
        assert_eq!(prompt.title, "Delete Session \"A\"?");
        assert_eq!(
            prompt.body,
            "This session is currently used as a Jump Host for 1 other session(s). Deleting it will reset those sessions to Direct connection. Continue?"
        );
        assert_eq!(prompt.confirm_label, "Delete");

        apply_delete(&prompt.item, &mut m).unwrap();
        let b = m.session("b").unwrap();
        assert_eq!(b.jump_host_mode, JumpHostMode::Direct);
        assert_eq!(b.jump_session_id, None);
        let list = SessionList::new(&m);
        assert!(!list.rows(&m).contains(&Row::Session("a".into())));
        assert!(list.rows(&m).contains(&Row::Session("b".into())));
    }

    #[test]
    fn delete_prompts_use_the_dart_wording() {
        let (_dir, mut m) = manager();
        m.create_session(ssh("a", "A")).unwrap();
        let f = m.create_folder(None, "Lab", "").unwrap();
        let plain = delete_prompt(&Row::Session("a".into()), &m).unwrap();
        assert_eq!(plain.body, "Are you sure you want to permanently delete this session?");
        let folder = delete_prompt(&Row::Folder(f.id.clone()), &m).unwrap();
        assert_eq!(folder.title, "Delete Folder \"Lab\"?");
        assert_eq!(folder.body, "Deleting this folder will delete all subfolders and sessions inside it. Continue?");
        assert_eq!(folder.confirm_label, "Delete All");
        assert_eq!(folder.item, ItemRef::Folder(f.id));
        assert_eq!(delete_prompt(&Row::Parent, &m), None);
    }

    // 'Ctrl+A selects every session, and more than 10 asks before opening'
    // and '10 sessions or fewer open without asking' (the texts).
    #[test]
    fn the_question_before_opening_many_uses_darts_words() {
        assert_eq!(open_many_prompt(1), None);
        assert_eq!(open_many_prompt(10), None);
        assert_eq!(
            open_many_prompt(11),
            Some((
                "Open 11 sessions?".to_string(),
                "This starts 11 connections at once, each in its own tab.".to_string()
            ))
        );
    }

    // 'the delete confirmation says when a selected session is a jump host'
    #[test]
    fn multi_delete_names_how_many_others_use_them_as_jump_host() {
        let (_dir, mut m) = manager();
        let via = |id: &str, name: &str, jump: &str| {
            let mut p = ssh(id, name);
            p.jump_host_mode = JumpHostMode::ExistingSession;
            p.jump_session_id = Some(jump.into());
            p
        };
        m.create_session(ssh("a", "A")).unwrap();
        m.create_session(via("b", "B", "a")).unwrap();
        m.create_session(via("c", "C", "a")).unwrap();
        m.create_session(via("d", "D", "b")).unwrap();
        m.create_session(ssh("e", "E")).unwrap();

        // b uses a, but goes too: only c and d are "others".
        let prompt = delete_many_prompt(&["a".to_string(), "b".to_string()], &m);
        assert_eq!(prompt.title, "Delete 2 sessions?");
        assert_eq!(prompt.body, "Are you sure you want to permanently delete these 2 sessions?");
        assert_eq!(
            prompt.detail.as_deref(),
            Some(
                "Some of them are used as a Jump Host by 2 other session(s). Those sessions will be reset to Direct connection."
            )
        );
        let plain = delete_many_prompt(&["c".to_string(), "e".to_string(), "d".to_string()], &m);
        assert_eq!(plain.title, "Delete 3 sessions?");
        assert_eq!(plain.detail, None);
    }

    #[test]
    fn drop_targets_accept_as_in_dart() {
        let (_dir, mut m) = manager();
        let outer = m.create_folder(None, "Outer", "").unwrap().id;
        let inner = m.create_folder(Some(&outer), "Inner", "").unwrap().id;
        let session = DragPayload { row: Row::Session("s".into()), name: "S".into(), parent_id: Some(inner.clone()) };
        let folder = DragPayload { row: Row::Folder(outer.clone()), name: "Outer".into(), parent_id: None };
        let here = Some(inner.as_str());

        // All Sessions takes anything not already at the root.
        assert_eq!(drop_destination(&DropTarget::Root, &session, here, &m), Some(None));
        assert_eq!(drop_destination(&DropTarget::Root, &folder, here, &m), None);
        // A folder refuses itself, its own descendants, and its children.
        assert_eq!(drop_destination(&DropTarget::Folder(outer.clone()), &session, here, &m), Some(Some(outer.clone())));
        assert_eq!(drop_destination(&DropTarget::Folder(inner.clone()), &session, here, &m), None);
        assert_eq!(drop_destination(&DropTarget::Crumb(outer.clone()), &folder, here, &m), None);
        assert_eq!(drop_destination(&DropTarget::Crumb(inner.clone()), &folder, here, &m), None);
        // `..` takes rows of the folder on screen, into its parent.
        assert_eq!(drop_destination(&DropTarget::Parent, &session, here, &m), Some(Some(outer.clone())));
        assert_eq!(drop_destination(&DropTarget::Parent, &folder, here, &m), None);
        // Up: into the parent of the folder on screen, not at the root.
        assert_eq!(drop_destination(&DropTarget::Up, &session, here, &m), Some(Some(outer.clone())));
        assert_eq!(drop_destination(&DropTarget::Up, &session, None, &m), None);
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;
    use crate::shell::root::test_support::{modal_count, press_and_release, root_window, top_modal};
    use gpui::TestAppContext;

    /// Opens the dialog and returns its content.
    fn open_dialog(root: &Entity<Root>, cx: &mut gpui::VisualTestContext) -> Entity<SessionsDialog> {
        let workspace = root.read_with(cx, |r, _| r.workspace().clone());
        let dialog = cx.update(|window, cx| SessionsDialog::open_entity(&workspace, window, cx));
        cx.run_until_parked();
        assert_eq!(modal_count(root, cx), 1);
        dialog
    }

    type Asked = Rc<std::cell::RefCell<Vec<String>>>;

    /// The dialog without `open_for`'s subscription: what it asks to connect
    /// is recorded instead of opened.
    fn recording_dialog(root: &Entity<Root>, cx: &mut gpui::VisualTestContext) -> (Entity<SessionsDialog>, Asked) {
        let workspace = root.read_with(cx, |r, _| r.workspace().clone());
        let asked: Asked = Rc::default();
        let log = asked.clone();
        let dialog = cx.update(|window, cx| {
            let dialog = cx.new(|cx| SessionsDialog::new(&workspace, window, cx));
            cx.subscribe(&dialog, move |_, event: &SessionsEvent, _| {
                if let SessionsEvent::Connect(id) = event.clone() {
                    log.borrow_mut().push(id);
                }
            })
            .detach();
            SessionsDialog::show(&dialog, window, cx);
            dialog
        });
        cx.run_until_parked();
        assert_eq!(modal_count(root, cx), 1);
        (dialog, asked)
    }

    /// SSH sessions at the root; the id is `id_<name>`.
    fn add_sessions(root: &Entity<Root>, names: &[&str], cx: &mut gpui::VisualTestContext) {
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        for name in names {
            let mut p = SessionProfile::new(format!("id_{name}"), name.to_string(), chrono::Local::now().naive_local());
            p.protocol = SessionProtocol::Ssh;
            p.host = format!("{name}.example");
            lock(&sessions).create_session(p).unwrap();
        }
    }

    fn pick(dialog: &Entity<SessionsDialog>, names: &[&str], cx: &mut gpui::VisualTestContext) {
        dialog.update(cx, |d, cx| {
            let sessions = d.sessions.clone();
            let m = lock(&sessions);
            for (i, name) in names.iter().enumerate() {
                d.list.click(&Row::Session(format!("id_{name}")), i > 0, false, &m);
            }
            cx.notify();
        });
        cx.run_until_parked();
    }

    /// Clicks `Open in File Explorer` in the menu of the session `name`.
    fn open_in_explorer(dialog: &Entity<SessionsDialog>, name: &str, cx: &mut gpui::VisualTestContext) {
        let row = Row::Session(format!("id_{name}"));
        dialog.update_in(cx, |d, window, cx| {
            d.show_menu(MenuTarget::Session, Some(row.clone()), gpui::point(gpui::px(240.0), gpui::px(200.0)), window, cx)
        });
        cx.run_until_parked();
        let entries = wired_only(menu_for(MenuTarget::Session, false));
        let at = entries.iter().position(|k| *k == MenuEntryKind::OpenInFileExplorer).expect("in the menu");
        press(Box::leak(format!("popup-menu-row-{at}").into_boxed_str()), cx);
    }

    fn menu_pick(root: &Entity<Root>, label: &str, cx: &mut gpui::VisualTestContext) {
        let labels = crate::widgets::menu::top_menu_labels(root, cx);
        let i = labels.iter().position(|l| l == label).unwrap_or_else(|| panic!("{label} in {labels:?}"));
        let at = cx.debug_bounds(Box::leak(format!("popup-menu-row-{i}").into_boxed_str())).expect("the menu row").center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn members(root: &Entity<Root>, id: &str, cx: &mut gpui::VisualTestContext) -> Vec<String> {
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let groups = ws.groups();
        let groups = groups.lock().unwrap();
        groups.get(id).map(|g| g.sessions.clone()).unwrap_or_default()
    }

    fn new_group(root: &Entity<Root>, sessions: &[&str], cx: &mut gpui::VisualTestContext) -> String {
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let sessions = sessions.iter().map(|s| s.to_string()).collect();
        ws.apply_group_ops(&[nexus_core::groups::GroupOp::Create { name: "app".into(), sessions }]).unwrap()[0].clone()
    }

    #[gpui::test]
    fn add_to_group_takes_every_selected_session(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        add_sessions(&root, &["a", "b"], cx);
        let id = new_group(&root, &[], cx);
        let dialog = open_dialog(&root, cx);
        pick(&dialog, &["a", "b"], cx);
        dialog.update_in(cx, |d, window, cx| {
            d.show_menu(MenuTarget::Session, Some(Row::Session("id_a".into())), gpui::point(gpui::px(240.0), gpui::px(200.0)), window, cx)
        });
        cx.run_until_parked();
        menu_pick(&root, "Add to group…", cx);
        menu_pick(&root, "app", cx);
        let mut got = members(&root, &id, cx);
        got.sort();
        assert_eq!(got, ["id_a", "id_b"]);
    }

    #[gpui::test]
    fn deleting_a_folder_removes_its_sessions_from_groups(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let prod = lock(&sessions).create_folder(None, "prod", "").unwrap().id;
        for (name, parent) in [("s1", Some(prod.clone())), ("s2", Some(prod.clone())), ("s3", None)] {
            let mut p = SessionProfile::new(format!("id_{name}"), name.into(), chrono::Local::now().naive_local());
            p.parent_id = parent;
            lock(&sessions).create_session(p).unwrap();
        }
        let id = new_group(&root, &["id_s1", "id_s2", "id_s3"], cx);
        let dialog = open_dialog(&root, cx);
        dialog.update_in(cx, |d, window, cx| d.finish_delete(&ItemRef::Folder(prod.clone()), window, cx));
        assert_eq!(members(&root, &id, cx), ["id_s3"]);
        // A multi-selection delete too.
        dialog.update_in(cx, |d, window, cx| d.finish_delete_many(&["id_s3".to_string()], window, cx));
        assert!(members(&root, &id, cx).is_empty());
    }

    #[gpui::test]
    fn deleting_a_folder_removes_its_local_sessions_from_groups_too(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let prod = lock(&sessions).create_folder(None, "prod", "").unwrap().id;
        let mut p = SessionProfile::new("id_sh".into(), "sh".into(), chrono::Local::now().naive_local());
        p.protocol = SessionProtocol::Local;
        p.parent_id = Some(prod.clone());
        lock(&sessions).create_session(p).unwrap();
        let id = new_group(&root, &["id_sh"], cx);
        let dialog = open_dialog(&root, cx);
        dialog.update_in(cx, |d, window, cx| d.finish_delete(&ItemRef::Folder(prod.clone()), window, cx));
        assert!(lock(&sessions).session("id_sh").is_none());
        assert!(members(&root, &id, cx).is_empty());
    }

    #[gpui::test]
    fn a_broken_groups_file_does_not_block_deletes(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        add_sessions(&root, &["a"], cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let file = ws.groups().lock().unwrap().folder().join(nexus_core::groups::GROUPS_FILE);
        std::fs::write(&file, "{not json").unwrap();
        let dialog = open_dialog(&root, cx);
        dialog.update_in(cx, |d, window, cx| d.finish_delete(&ItemRef::Session("id_a".into()), window, cx));
        assert!(lock(&ws.sessions()).session("id_a").is_none());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{not json");
    }

    #[gpui::test]
    fn opening_the_sessions_dialog_reads_groups_again(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        let folder = ws.groups().lock().unwrap().folder().to_path_buf();
        assert!(ws.groups().lock().unwrap().groups().is_empty());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join(nexus_core::groups::GROUPS_FILE),
            r#"{"format":"nxgroups","version":1,"groups":[{"id":"g","name":"web","sessions":[]}]}"#,
        )
        .unwrap();
        open_dialog(&root, cx);
        assert_eq!(ws.groups().lock().unwrap().groups().len(), 1);
    }

    // `_openSessionInFileExplorer`
    #[gpui::test]
    fn open_in_file_explorer_opens_a_tab_on_that_node(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        // The new pane lists its node on the workspace's thread.
        cx.executor().allow_parking();
        add_sessions(&root, &["web"], cx);
        let dialog = open_dialog(&root, cx);
        pick(&dialog, &["web"], cx);
        open_in_explorer(&dialog, "web", cx);
        assert_eq!(modal_count(&root, cx), 0, "the menu and the dialog are gone");
        root.read_with(cx, |r, cx| {
            assert_eq!(r.shown_page(), crate::shell::root::Page::FileExplorer);
            assert_eq!(r.file_explorer_page().read(cx).front_target().session_id(), Some("id_web"));
        });
    }

    /// Dart does nothing for a local session, so the entry is not clickable.
    #[gpui::test]
    fn a_local_session_cannot_be_opened_in_the_file_explorer(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let mut p = SessionProfile::new("id_sh".into(), "sh".into(), chrono::Local::now().naive_local());
        p.protocol = SessionProtocol::Local;
        lock(&sessions).create_session(p).unwrap();
        let dialog = open_dialog(&root, cx);
        pick(&dialog, &["sh"], cx);
        let enabled = dialog.update(cx, |d, cx| {
            d.menu_items(vec![MenuEntryKind::OpenInFileExplorer], Some(Row::Session("id_sh".into())), false, cx)
                .into_iter()
                .any(|item| matches!(item, MenuItem::Action { enabled: true, .. }))
        });
        assert!(!enabled);
    }

    fn press(selector: &'static str, cx: &mut gpui::VisualTestContext) {
        let button = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_click(button, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    // 'Ctrl+A selects every session, and more than 10 asks before opening'
    #[gpui::test]
    fn more_than_ten_asks_before_connecting(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let names: Vec<String> = (1..=10).map(|i| format!("s{i:02}")).collect();
        add_sessions(&root, &names.iter().map(String::as_str).collect::<Vec<_>>(), cx);
        let (_dialog, asked) = recording_dialog(&root, cx);
        // LOCAL and the ten: eleven sessions.
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2, "the question is open");
        assert!(asked.borrow().is_empty(), "nothing opens before the answer");
        press("confirm-cancel", cx);
        assert_eq!(modal_count(&root, cx), 1, "Cancel keeps the Sessions dialog");
        assert!(asked.borrow().is_empty());

        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2);
        press("confirm-ok", cx);
        let mut expected = vec!["sess_local_default".to_string()];
        expected.extend(names.iter().map(|n| format!("id_{n}")));
        assert_eq!(*asked.borrow(), expected, "all of them, in list order");
        assert_eq!(modal_count(&root, cx), 0, "the Sessions dialog closed");
    }

    // Picking from the search box (2026-12-21 design): the keys never reach
    // the text, the footer counts the picks, Enter opens them.
    #[gpui::test]
    fn the_search_box_picks_sessions_and_enter_opens_them(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        add_sessions(&root, &["kng-01", "kng-02", "kng-03", "web"], cx);
        let (dialog, asked) = recording_dialog(&root, cx);
        cx.simulate_keystrokes("/");
        cx.simulate_input("kng");
        cx.run_until_parked();
        cx.simulate_keystrokes("shift-down");
        cx.simulate_keystrokes("ctrl-down ctrl-space");
        cx.run_until_parked();
        let (query, focused) = dialog.update_in(cx, |d, window, cx| (d.search.read(cx).value().to_string(), d.search_focused(window, cx)));
        assert_eq!(query, "kng", "the keys did not edit the text");
        assert!(focused, "the search box keeps the keys");
        assert!(cx.debug_bounds("sessions-selected-count").is_some(), "the footer counts the picks");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(*asked.borrow(), vec!["id_kng-01".to_string(), "id_kng-02".into(), "id_kng-03".into()]);
        assert_eq!(modal_count(&root, cx), 0);
    }

    #[gpui::test]
    fn ctrl_enter_in_the_search_box_opens_every_session_found(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        add_sessions(&root, &["kng-01", "web", "kng-02"], cx);
        let (_dialog, asked) = recording_dialog(&root, cx);
        cx.simulate_keystrokes("/");
        cx.simulate_input("kng");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sessions-selected-count").is_none(), "one session: no count");
        cx.simulate_keystrokes("ctrl-enter");
        cx.run_until_parked();
        assert_eq!(*asked.borrow(), vec!["id_kng-01".to_string(), "id_kng-02".into()]);
    }

    // '10 sessions or fewer open without asking' and 'Ctrl+click adds
    // sessions and Enter opens them all in list order'
    #[gpui::test]
    fn ten_or_fewer_connect_without_asking_in_list_order(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        add_sessions(&root, &["a", "b", "c"], cx);
        let (dialog, asked) = recording_dialog(&root, cx);
        pick(&dialog, &["c", "a"], cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(*asked.borrow(), vec!["id_a".to_string(), "id_c".to_string()]);
        assert_eq!(modal_count(&root, cx), 0);
    }

    // 'the dialog Connect button opens the whole selection, with no count on it'
    #[gpui::test]
    fn the_connect_button_opens_the_whole_selection(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        add_sessions(&root, &["a", "b", "c"], cx);
        let (dialog, asked) = recording_dialog(&root, cx);
        pick(&dialog, &["b", "c"], cx);
        press("sessions-connect", cx);
        assert_eq!(*asked.borrow(), vec!["id_b".to_string(), "id_c".to_string()]);
    }

    // 'Delete removes every selected session after one confirmation'
    #[gpui::test]
    fn delete_removes_every_selected_session_after_one_confirmation(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        add_sessions(&root, &["a", "b", "c"], cx);
        let (dialog, _) = recording_dialog(&root, cx);
        pick(&dialog, &["a", "c"], cx);
        cx.simulate_keystrokes("delete");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2, "one question");
        assert_eq!(lock(&sessions).sessions().len(), 4, "nothing is deleted before the answer");
        press("confirm-ok", cx);
        assert_eq!(modal_count(&root, cx), 1);
        let left: Vec<String> = lock(&sessions).sessions().iter().map(|s| s.id.clone()).collect();
        assert!(left.contains(&"id_b".to_string()) && left.len() == 2, "{left:?}");
        assert!(!dialog.read_with(cx, |d, _| d.list.is_multi()));
    }

    // 'single-item shortcuts do nothing on a multi-selection' and 'the menu
    // of a multi-selection offers Connect and Delete for all, and nothing
    // single'
    #[gpui::test]
    fn single_item_actions_do_nothing_on_a_multi_selection(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        add_sessions(&root, &["a", "b"], cx);
        let (dialog, _) = recording_dialog(&root, cx);
        pick(&dialog, &["a", "b"], cx);
        let before = lock(&sessions).sessions().len();
        for keys in ["ctrl-d", "ctrl-c", "ctrl-x", "alt-enter"] {
            cx.simulate_keystrokes(keys);
            cx.run_until_parked();
        }
        assert_eq!(lock(&sessions).sessions().len(), before, "no duplicate");
        assert!(!lock(&sessions).has_clipboard(), "nothing cut or copied");
        assert_eq!(modal_count(&root, cx), 1, "no Properties dialog");

        let items = dialog.update(cx, |d, cx| {
            let kinds = wired_only(menu_for(MenuTarget::Session, false));
            d.menu_items(kinds, Some(Row::Session("id_a".into())), false, cx)
                .into_iter()
                .filter_map(|item| match item {
                    MenuItem::Action { label, enabled, .. } => Some((label.to_string(), enabled)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        assert!(items.iter().any(|(label, _)| label == "Duplicate"), "{items:?}");
        for (label, enabled) in items {
            assert_eq!(enabled, matches!(label.as_str(), "Connect" | "Delete"), "{label}");
        }
    }

    /// Final review: a dialog opened from a menu row hands the keyboard back
    /// to the Sessions dialog, not to the menu that is gone by then.
    #[gpui::test]
    fn the_keyboard_is_back_in_the_list_after_a_dialog_opened_from_the_menu(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        add_sessions(&root, &["web"], cx);
        let dialog = open_dialog(&root, cx);
        pick(&dialog, &["web"], cx);
        let row = Row::Session("id_web".into());
        dialog.update_in(cx, |d, window, cx| {
            d.show_menu(MenuTarget::Session, Some(row.clone()), gpui::point(gpui::px(240.0), gpui::px(200.0)), window, cx)
        });
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2, "the menu is open");
        // By label: the menu also holds `Add to group…` (session groups).
        menu_pick(&root, "Properties", cx);
        assert_eq!(modal_count(&root, cx), 2, "Properties took the menu's place");

        press("properties-cancel", cx);
        assert_eq!(modal_count(&root, cx), 1, "back in the Sessions dialog");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0, "Escape reaches the Sessions dialog");
    }

    // `_changeFolderCredentials`
    #[gpui::test]
    fn the_folder_menu_changes_credentials_and_says_how_many(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let folder = lock(&sessions).create_folder(None, "F", "").unwrap().id;
        for name in ["a", "b"] {
            let mut p = SessionProfile::new(format!("id_{name}"), name.to_string(), chrono::Local::now().naive_local());
            p.parent_id = Some(folder.clone());
            p.protocol = SessionProtocol::Ssh;
            p.host = format!("{name}.example");
            p.username = "admin".into();
            lock(&sessions).create_session(p).unwrap();
        }
        let dialog = open_dialog(&root, cx);
        let row = Row::Folder(folder.clone());
        dialog.update_in(cx, |d, window, cx| d.run_menu(MenuEntryKind::ChangeCredentials, Some(&row), window, cx));
        cx.run_until_parked();
        let credentials = top_modal::<ChangeCredentialsDialog>(&root, cx).expect("the Change Credentials dialog");
        credentials.update_in(cx, |d, window, cx| d.type_username("ops", window, cx));
        cx.run_until_parked();
        press("cred-apply", cx);

        assert_eq!(modal_count(&root, cx), 1, "the Sessions dialog stays");
        assert_eq!(root.read_with(cx, |r, _| r.toast_text()).as_deref(), Some("Updated 2 session(s) in \"F\""));
        let m = lock(&sessions);
        let inside: Vec<&str> =
            m.sessions().iter().filter(|s| s.parent_id.as_deref() == Some(folder.as_str())).map(|s| s.username.as_str()).collect();
        assert_eq!(inside, ["ops", "ops"]);
    }

    fn folder_dialog(root: &Entity<Root>, cx: &mut gpui::VisualTestContext) -> Entity<FolderDialog> {
        top_modal::<FolderDialog>(root, cx).expect("the folder dialog is on top")
    }

    fn type_folder_name(root: &Entity<Root>, name: &str, cx: &mut gpui::VisualTestContext) {
        let input = folder_dialog(root, cx).read_with(cx, |d, _| d.name.clone());
        let name = name.to_string();
        cx.update(|window, cx| input.update(cx, |s, cx| s.set_value(name, window, cx)));
    }

    fn press_confirm(cx: &mut gpui::VisualTestContext) {
        let confirm = cx.debug_bounds("folder-dialog-confirm").expect("the confirm button").center();
        cx.simulate_click(confirm, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn folder_error(root: &Entity<Root>, cx: &mut gpui::VisualTestContext) -> Option<String> {
        folder_dialog(root, cx).read_with(cx, |d, _| d.error.clone())
    }

    // 'Folder Properties refuses a name already used'
    #[gpui::test]
    fn a_folder_name_that_exists_keeps_the_dialog_open_with_darts_message(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        lock(&sessions).create_folder(None, "one", "").unwrap();
        let two = lock(&sessions).create_folder(None, "two", "").unwrap();
        let dialog = open_dialog(&root, cx);
        dialog.update(cx, |d, _| {
            let sessions = d.sessions.clone();
            d.list.select_row(&Row::Folder(two.id.clone()), &lock(&sessions));
        });
        dialog.update_in(cx, |d, window, cx| d.edit_properties(window, cx));
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2, "Folder Properties is open");

        type_folder_name(&root, "ONE", cx);
        press_confirm(cx);
        assert_eq!(modal_count(&root, cx), 2, "the dialog stays open");
        assert_eq!(folder_error(&root, cx).as_deref(), Some("\"ONE\" already exists in this folder."));
        assert!(cx.debug_bounds("folder-dialog-error").is_some(), "the error line is drawn");
        assert_eq!(lock(&sessions).folders().iter().find(|f| f.id == two.id).unwrap().name, "two");

        // Its own name in another case is not a clash; a free name is taken.
        type_folder_name(&root, "TWO", cx);
        press_confirm(cx);
        assert_eq!(modal_count(&root, cx), 1);
        assert_eq!(lock(&sessions).folders().iter().find(|f| f.id == two.id).unwrap().name, "TWO");
    }

    // 'New Folder refuses a name that cannot be a folder'
    #[gpui::test]
    fn a_reserved_folder_name_is_refused(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let dialog = open_dialog(&root, cx);
        let before = lock(&sessions).folders().len();
        dialog.update_in(cx, |d, window, cx| d.new_folder(None, window, cx));
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2, "Create New Folder is open");

        for (name, why) in [
            ("a/b", "A name cannot contain < > : \" / \\ | ? *"),
            ("CON", "\"CON\" is reserved by Windows."),
            ("x.", "A name cannot end with a dot or a space."),
        ] {
            type_folder_name(&root, name, cx);
            press_confirm(cx);
            assert_eq!(modal_count(&root, cx), 2, "{name} keeps the dialog open");
            assert_eq!(folder_error(&root, cx).as_deref(), Some(why), "{name}");
        }
        // An empty name does nothing at all.
        type_folder_name(&root, "   ", cx);
        press_confirm(cx);
        assert_eq!(modal_count(&root, cx), 2);
        assert_eq!(lock(&sessions).folders().len(), before, "nothing was created");

        // Enter in the field confirms a usable name.
        type_folder_name(&root, "Lab", cx);
        let input = folder_dialog(&root, cx).read_with(cx, |d, _| d.name.clone());
        cx.update(|window, cx| {
            let focus = input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        assert!(lock(&sessions).folders().iter().any(|f| f.name == "Lab"));
    }

    // 'opening the window reads the folder again'
    #[gpui::test]
    fn opening_the_dialog_shows_a_session_file_added_outside(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        assert!(lock(&sessions).uses_folder());
        let folder = lock(&sessions).storage_folder().to_path_buf();
        std::fs::write(folder.join("added.nxsh"), r#"{"format":"nxsh","version":1,"host":"h"}"#).unwrap();
        assert!(!lock(&sessions).sessions().iter().any(|s| s.name == "added"), "not read yet");

        let dialog = open_dialog(&root, cx);
        let added = lock(&sessions).sessions().iter().find(|s| s.name == "added").map(|s| s.id.clone());
        let added = added.expect("the dialog read the folder again");
        let rows = dialog.read_with(cx, |d, _| d.list.rows(&lock(&d.sessions)));
        assert!(rows.contains(&Row::Session(added)), "{rows:?}");
        assert!(cx.debug_bounds("sessions-storage-warning").is_none(), "nothing to warn about");
    }

    // 'files that cannot be read are announced'
    #[gpui::test]
    fn files_that_cannot_be_read_are_announced(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let folder = lock(&sessions).storage_folder().to_path_buf();
        std::fs::write(folder.join("bad.nxsh"), "{").unwrap();
        open_dialog(&root, cx);
        assert_eq!(
            lock(&sessions).storage_warning().as_deref(),
            Some("1 file could not be read and is left as it is.")
        );
        assert!(cx.debug_bounds("sessions-storage-warning").is_some(), "the line is drawn");
    }

    /// Review Focus 4: a change that the folder did not take is a line above
    /// the table, and the row shows what is on disk.
    #[gpui::test]
    fn an_outside_change_shows_the_warning_line_not_a_toast(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let mut web = SessionProfile::new("sess_web".into(), "web01".into(), chrono::Local::now().naive_local());
        web.protocol = SessionProtocol::Ssh;
        web.host = "web01.example".into();
        lock(&sessions).create_session(web).unwrap();
        let dialog = open_dialog(&root, cx);
        assert!(cx.debug_bounds("sessions-storage-warning").is_none());

        // Changed behind the app's back, after the dialog read the folder.
        let file = lock(&sessions).storage_folder().join("web01.nxsh");
        let text = std::fs::read_to_string(&file).unwrap().replacen("web01.example", "web01.outside", 1);
        std::fs::write(&file, text).unwrap();

        let properties = dialog.update_in(cx, |d, window, cx| d.open_properties("sess_web".into(), window, cx));
        let properties = properties.expect("Properties");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2);
        properties.update_in(cx, |p, window, cx| p.rename_and_save("web02", window, cx));
        cx.run_until_parked();

        assert_eq!(modal_count(&root, cx), 1, "Properties closed; the Sessions window reports");
        // The store names the session as the refused change had it.
        let expected = "\"web02\" changed outside the app, so your change was not saved. Make it again.";
        assert_eq!(lock(&sessions).storage_warning().as_deref(), Some(expected));
        assert!(cx.debug_bounds("sessions-storage-warning").is_some(), "the line is drawn");
        assert!(root.read_with(cx, |r, _| r.toast_text().is_none()), "not a toast");
        let m = lock(&sessions);
        let on_disk = m.session("sess_web").expect("still there");
        assert_eq!((on_disk.name.as_str(), on_disk.host.as_str()), ("web01", "web01.outside"));
        let rows = dialog.read_with(cx, |d, _| d.list.rows(&m));
        assert!(rows.contains(&Row::Session("sess_web".into())));
    }

    #[gpui::test]
    fn the_footer_buttons_connect_and_close(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        open_dialog(&root, cx);
        let connect = cx.debug_bounds("sessions-connect").expect("Connect");
        let close = cx.debug_bounds("sessions-close").expect("Close");
        assert_eq!(f32::from(close.left() - connect.right()), 10.0, "10 px apart");
        cx.simulate_click(close.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
    }

    fn open_sessions(root: &Entity<Root>, cx: &mut gpui::VisualTestContext) {
        let workspace = root.read_with(cx, |r, _| r.workspace().clone());
        cx.update(|window, cx| SessionsDialog::open_for(&workspace, window, cx));
        cx.run_until_parked();
        assert_eq!(modal_count(root, cx), 1);
    }

    #[gpui::test]
    fn ctrl_n_opens_the_properties_dialog(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        open_sessions(&root, cx);
        cx.simulate_keystrokes("ctrl-n");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2);
    }

    #[gpui::test]
    fn alt_enter_and_the_toolbar_button_edit_the_selection(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        open_sessions(&root, cx);
        cx.simulate_keystrokes("alt-enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2, "the seeded session is selected");
        root.update_in(cx, |r, _, cx| r.pop_modal(cx));
        cx.run_until_parked();
        let button = cx.debug_bounds("sessions-properties").expect("Properties button").center();
        cx.simulate_click(button, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2);
    }

    #[gpui::test]
    fn folder_properties_saves_and_keeps_a_selection(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let folder = lock(&sessions).create_folder(None, "Lab", "").unwrap();
        open_sessions(&root, cx);
        // Folders sort first: the new folder is the selected first row.
        cx.simulate_keystrokes("alt-enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2, "Folder Properties is open");
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_input("Bench");
        let save = cx.debug_bounds("folder-dialog-confirm").expect("Save").center();
        cx.simulate_click(save, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        assert_eq!(lock(&sessions).folders().iter().find(|f| f.id == folder.id).unwrap().name, "Bench");
        // The toolbar still acts on a selection after the refresh.
        assert!(cx.debug_bounds("sessions-properties").is_some());
    }

    #[gpui::test]
    fn tab_walks_the_list_the_search_and_the_footer(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        add_sessions(&root, &["web"], cx);
        let (dialog, asked) = recording_dialog(&root, cx);
        pick(&dialog, &["web"], cx);
        cx.simulate_keystrokes("tab");
        cx.simulate_input("web");
        cx.run_until_parked();
        assert_eq!(dialog.read_with(cx, |d, _| d.list.query().to_string()), "web");
        // "Show this dialog box at startup".
        cx.simulate_keystrokes("tab");
        let before = dialog.read_with(cx, |d, _| d.show_at_startup);
        press_and_release(cx, "space");
        assert_eq!(dialog.read_with(cx, |d, _| d.show_at_startup), !before);
        // Connect, then Close: Enter there closes, and connects nothing.
        cx.simulate_keystrokes("tab tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 0);
        assert!(asked.borrow().is_empty());
    }

    #[gpui::test]
    fn tab_moves_between_the_fields_of_the_folder_dialog(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let made: Rc<std::cell::RefCell<Vec<(String, String)>>> = Rc::default();
        let log = made.clone();
        cx.update(|window, cx| {
            FolderDialog::open(FolderForm::create(), sessions, None, None, window, cx, move |name, description, _, _| {
                log.borrow_mut().push((name, description));
            })
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        cx.simulate_input("the lab");
        cx.simulate_keystrokes("tab tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 0);
        assert_eq!(*made.borrow(), [("New Folder".to_string(), "the lab".to_string())]);
    }
}
