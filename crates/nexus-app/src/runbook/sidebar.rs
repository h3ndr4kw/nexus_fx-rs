//! The sidebar of the Nexus page: a Files tab and one tab for each open
//! document, in a framed panel (`InteractiveRunbookSidebar`,
//! `interactive_runbook_sidebar.dart`, `_view.dart`). The Files tab is in
//! `files_tab.rs`, the document tab in `doc_tab.rs`.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Render, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, canvas, div, px, svg,
};
use nexus_core::runbook::models::PlaybookDocument;
use nexus_core::runbook::parser::PlaybookParser;
use nexus_core::runbook::tree::{self, TreeNode};
use nexus_core::runbook::typography::{MAX_ZOOM, MIN_ZOOM, NotebookTypography, ZOOM_STEP, clamp_zoom};
use nexus_core::settings::{Settings, SettingsStore, TabStyle};
use nexus_core::workspace::Workspace;

use crate::runbook::running::{PickRequest, RunRequest};
use crate::runbook::editing::{Editing, Stamp, stamp};
use crate::assets::IconName;
use crate::nexus::tab_strip::{list_pad_left, tab_metrics};
use crate::shell::title_bar::dart_tooltip;
use crate::shell::toast::ToastKind;
use crate::terminal::view::terminal_font_family;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::tab_strip::{TabSlot, tab_frame, tab_slot};

/// `StyledTabBarFrame` height of the Nexus Notebook (as the other strips).
pub const STRIP_HEIGHT: f32 = 36.0;
/// Dart's `'Courier'`, as the rest of the app draws it.
pub const MONO: &str = crate::theme::MONO;

/// What the sidebar asks of the page that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunbookEvent {
    /// The close button of the tab bar.
    Close,
    Toast(SharedString, ToastKind, Duration),
    Run(RunRequest),
    /// The cell being sent is to be stopped.
    Stop,
    PickTarget(PickRequest),
}

impl EventEmitter<RunbookEvent> for RunbookSidebar {}

/// `_OpenRunbookTab`.
pub struct OpenTab {
    pub path: PathBuf,
    pub name: String,
    pub doc: Option<PlaybookDocument>,
    pub error: Option<String>,
    /// The file as it was read or last written: a change since is not written over.
    pub stamp: Option<Stamp>,
    /// "(Saved)" after a save, for two seconds.
    pub saved: bool,
}

/// The settings the sidebar draws by, read on each render.
pub struct Look {
    pub root: PathBuf,
    /// The default folder is made when it is missing (`createDirectoryIfMissing`).
    pub create_root: bool,
    pub typography: NotebookTypography,
    pub max_width: f64,
    pub render_markdown: bool,
    pub zoom: f64,
    pub tab_style: TabStyle,
}

pub struct RunbookSidebar {
    pub(crate) workspace: Workspace,
    pub(crate) focus: FocusHandle,
    pub(crate) root: PathBuf,
    pub(crate) nodes: Vec<TreeNode>,
    pub(crate) expanded: HashSet<String>,
    pub(crate) sel_dir: Option<PathBuf>,
    pub(crate) sel_file: Option<PathBuf>,
    /// `_clipboardPath` and `_isCutOperation`.
    pub(crate) clip: Option<(PathBuf, bool)>,
    pub(crate) tabs: Vec<OpenTab>,
    /// 0 is the Files tab, then one for each open document.
    pub(crate) active: usize,
    pub(crate) hovered_tab: Option<usize>,
    pub(crate) files_scroll: ScrollHandle,
    pub(crate) doc_scroll: ScrollHandle,
    pub(crate) sel_block: Option<String>,
    pub(crate) last_block: Option<String>,
    /// `g` pressed once, waiting for the second.
    pub(crate) pending_g: bool,
    /// The width at the last paint: a narrow toolbar wraps.
    pub(crate) width: Rc<Cell<f32>>,
    /// The notebook zoom, shown at once; Settings follows.
    pub(crate) zoom: f64,
    /// The stored zoom as last taken, to see it changed from outside.
    seen_zoom: f64,
    zoom_writes: usize,
    pub(crate) editing: Editing,
    /// The file and cell being sent.
    pub(crate) running: Option<(String, String)>,
    /// The cell being sent was changed since: this run is not its last one.
    pub(crate) sent_is_stale: bool,
    /// The last Ctrl or Shift Enter, to tell a held key.
    pub(crate) last_enter: Option<std::time::Instant>,
    /// The target chosen for a notebook, by file (not written in it).
    pub(crate) notebook_targets: HashMap<String, String>,
    /// The tabs the Command Pane sends to now, as the page last said.
    pub(crate) synced_names: Vec<String>,
}

impl RunbookSidebar {
    pub fn new(workspace: Workspace, cx: &mut Context<Self>) -> Self {
        let mut this = RunbookSidebar {
            workspace,
            focus: cx.focus_handle(),
            root: PathBuf::new(),
            nodes: Vec::new(),
            expanded: HashSet::new(),
            sel_dir: None,
            sel_file: None,
            clip: None,
            tabs: Vec::new(),
            active: 0,
            hovered_tab: None,
            files_scroll: ScrollHandle::new(),
            doc_scroll: ScrollHandle::new(),
            sel_block: None,
            last_block: None,
            pending_g: false,
            width: Rc::new(Cell::new(0.0)),
            zoom: 1.0,
            seen_zoom: 1.0,
            zoom_writes: 0,
            editing: Editing::default(),
            running: None,
            sent_is_stale: false,
            last_enter: None,
            notebook_targets: HashMap::new(),
            synced_names: Vec::new(),
        };
        this.zoom = this.stored_zoom();
        this.seen_zoom = this.zoom;
        let (root, create) = this.resolved_root();
        this.root = root;
        this.make_root(create);
        this.reload();
        this
    }

    /// `isFocused`: the keyboard is in the sidebar.
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// `focusSidebar`.
    pub fn focus_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.active == 0 && self.selected_index().is_none() && !self.nodes.is_empty() {
            self.select_node(0, cx);
        }
        cx.notify();
    }

    // ---- settings ----

    fn stored_zoom(&self) -> f64 {
        let settings = self.workspace.settings();
        let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
        clamp_zoom(settings.get().notebook_zoom)
    }

    /// The folder the Files tab shows and whether it is the default one.
    fn resolved_root(&self) -> (PathBuf, bool) {
        let settings = self.workspace.settings();
        let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
        let folder = settings.get().runbook_folder.trim().to_string();
        if folder.is_empty() { (self.workspace.paths().default_runbook_dir(), true) } else { (PathBuf::from(folder), false) }
    }

    /// `_resolveDirectoryPath`: the default folder is made when missing.
    fn make_root(&self, create: bool) {
        if create {
            let _ = std::fs::create_dir_all(&self.root);
        }
    }

    pub(crate) fn look(&self, window: &Window) -> Look {
        let (root, create_root) = self.resolved_root();
        let settings = self.workspace.settings();
        let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
        let s: &Settings = settings.get();
        let terminal_font = terminal_font_family(s.nexus_terminal_font_family, &window.text_system().all_font_names());
        Look {
            root,
            create_root,
            typography: NotebookTypography { zoom: self.zoom, ..NotebookTypography::from_settings(s, &terminal_font) },
            max_width: s.notebook_max_width,
            render_markdown: s.notebook_render_markdown,
            zoom: self.zoom,
            tab_style: s.nexus_tab_style,
        }
    }

    /// Writes a setting off the UI thread, as the other views do.
    pub(crate) fn write_settings(&self, cx: &mut Context<Self>, change: impl Fn(&mut Settings) + Send + 'static) {
        let store = self.workspace.settings();
        cx.background_executor()
            .spawn(async move {
                // A store that failed to load is read-only; its banner says so.
                let _ = SettingsStore::update_blocking(&store, change);
            })
            .detach();
    }

    /// `didUpdateWidget`: the folder in Settings changed under the open sidebar,
    /// or the zoom did ("Reset to defaults").
    fn follow_settings(&mut self, look: &mut Look) {
        let stored = self.stored_zoom();
        // While a zoom of this sidebar is being written the file is behind it.
        if self.zoom_writes == 0 && stored != self.seen_zoom {
            self.seen_zoom = stored;
            self.zoom = stored;
            look.zoom = stored;
            look.typography.zoom = stored;
        }
        if look.root != self.root {
            self.root = look.root.clone();
            self.make_root(look.create_root);
            self.expanded.clear();
            self.sel_dir = None;
            self.sel_file = None;
            self.reload();
        }
    }

    pub(crate) fn toast(&self, text: impl Into<SharedString>, kind: ToastKind, cx: &mut Context<Self>) {
        cx.emit(RunbookEvent::Toast(text.into(), kind, Duration::from_secs(4)));
    }

    // ---- documents ----

    /// `_openFileInTab`: the file's tab, made when it is not open yet.
    pub fn open_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let key = tree::normalize(path);
        if let Some(i) = self.tabs.iter().position(|t| tree::normalize(&t.path) == key) {
            self.active = i + 1;
            self.reset_block_selection();
            self.focus_content(window, cx);
            cx.notify();
            return;
        }
        let name = tree::file_name(path);
        let tab = match PlaybookParser::load_from_path(path) {
            Ok(doc) => OpenTab { path: path.to_path_buf(), name, doc: Some(doc), error: None, stamp: stamp(path), saved: false },
            Err(e) => OpenTab { path: path.to_path_buf(), error: Some(format!("Failed to load {name}: {e}")), name, doc: None, stamp: None, saved: false },
        };
        let loaded = tab.doc.is_some();
        self.tabs.push(tab);
        self.active = self.tabs.len();
        self.reset_block_selection();
        if loaded {
            self.focus_content(window, cx);
        }
        cx.notify();
    }

    /// `_closeTab`.
    pub fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let closed = self.tabs.remove(index);
        if let Some(doc) = closed.doc {
            self.forget_deleted(&doc.file_path);
        }
        if self.tabs.is_empty() || self.active == index + 1 {
            self.active = 0;
        } else if self.active > index + 1 {
            self.active -= 1;
        }
        self.reset_block_selection();
        cx.notify();
    }

    pub(crate) fn reset_block_selection(&mut self) {
        self.sel_block = None;
        self.last_block = None;
        self.pending_g = false;
        self.editing.editor = None;
        self.editing.command.clear();
    }

    /// `_focusActiveTabContent`.
    pub(crate) fn focus_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    /// `_selectNextSidebarTab` and `_selectPreviousSidebarTab`.
    pub fn step_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let total = 1 + self.tabs.len();
        if total <= 1 {
            return;
        }
        self.active = (self.active as isize + delta).rem_euclid(total as isize) as usize;
        self.reset_block_selection();
        self.focus_content(window, cx);
        cx.notify();
    }

    /// `_closeActiveSidebarTab`.
    pub fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active > 0 && self.active <= self.tabs.len() {
            self.close_tab(self.active - 1, cx);
            self.focus_content(window, cx);
        }
    }

    /// The paths of the open documents, for a test.
    #[cfg(test)]
    pub fn open_paths(&self) -> Vec<PathBuf> {
        self.tabs.iter().map(|t| t.path.clone()).collect()
    }

    // ---- zoom ----

    /// `_stepNotebookZoom`.
    pub(crate) fn step_zoom(&mut self, direction: i32, cx: &mut Context<Self>) {
        let next = clamp_zoom(self.zoom + direction as f64 * ZOOM_STEP);
        if next != self.zoom {
            self.set_zoom(next, cx);
        }
    }

    /// `_resetNotebookZoom` and the steps: shown at once, saved off the UI thread.
    pub(crate) fn set_zoom(&mut self, zoom: f64, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom = zoom;
        self.zoom_writes += 1;
        let store = self.workspace.settings();
        cx.spawn(async move |this, cx| {
            // A store that failed to load is read-only; its banner says so.
            let _ = cx.background_executor().spawn(async move { SettingsStore::update_blocking(&store, move |s| s.notebook_zoom = zoom) }).await;
            let _ = this.update(cx, |this, cx| {
                this.zoom_writes -= 1;
                this.seen_zoom = this.stored_zoom();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // ---- keys ----

    /// The keys of the sidebar (`_handleFilesKey`, `_handleDocumentKey`, the tab
    /// shortcuts). True when the key was used.
    pub fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        let ctrl = m.control || m.platform;
        if self.editing_key(e, window, cx) {
            return true;
        }
        // The sidebar's own tab keys (the page leaves them to it while it is active).
        if ctrl && !m.alt {
            match (key, m.shift) {
                ("tab" | "t", false) | ("pagedown", _) => {
                    if !e.is_held {
                        self.step_tab(1, window, cx);
                    }
                    return true;
                }
                ("tab" | "t", true) | ("pageup", _) => {
                    if !e.is_held {
                        self.step_tab(-1, window, cx);
                    }
                    return true;
                }
                ("w", false) => {
                    if !e.is_held {
                        self.close_active_tab(window, cx);
                    }
                    return true;
                }
                ("=" | "+" | "add", _) if self.active > 0 => {
                    self.step_zoom(1, cx);
                    return true;
                }
                ("-" | "subtract", _) if self.active > 0 => {
                    self.step_zoom(-1, cx);
                    return true;
                }
                _ => {}
            }
        }
        // Typing in a block or in the find field is not for the keys below.
        if self.typing(window, cx) {
            return false;
        }
        if self.active == 0 { self.files_key(e, window, cx) } else { self.document_key(e, window, cx) }
    }

    // ---- drawing ----

    fn caption_close(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("runbook-close")
            .debug_selector(|| "runbook-close".to_string())
            .flex_shrink_0()
            .mx(px(2.0))
            .w(px(28.0))
            .h(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.0))
            .cursor_pointer()
            .group("runbook-close-group")
            .hover(|s| s.bg(Rgba8::hex(0xC42B1C).hsla()))
            .tooltip(dart_tooltip("Close sidebar"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RunbookEvent::Close)))
            .child(svg().path(IconName::Close.path()).size(px(14.0)).text_color(p.dim_text(0.7).hsla()))
            .into_any_element()
    }

    fn tab_bar(&self, look: &Look, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let style = look.tab_style;
        let pad = if style == TabStyle::Pill { 4.0 } else { 0.0 };
        let _ = list_pad_left;
        let mut slots: Vec<AnyElement> = Vec::new();
        let files_active = self.active == 0;
        let mut files_look = tab_metrics(style, files_active, self.hovered_tab == Some(0), p, p.background);
        // The Files tab cannot be closed: no button and no space for one.
        files_look.close_visible = false;
        files_look.close_gap = 0.0;
        files_look.close_pad = 0.0;
        files_look.close_icon_size = 0.0;
        let files_tint = if files_active { p.primary } else { p.dim_text(0.75) };
        slots.push(
            tab_slot(TabSlot {
                ids: ["runbook-tab-files".into(), "runbook-tab-files-box".into(), "runbook-tab-files-close".into()],
                selectors: ["runbook-tab-files".to_string(), "runbook-tab-files-close".to_string()],
                look: files_look,
                style,
                width: None,
                lead: svg().path(IconName::FolderOpen.path()).size(px(15.0)).flex_shrink_0().mr(px(6.0)).text_color(files_tint.hsla()).into_any_element(),
                title: "Files".into(),
                trail: None,
                close_tooltip: None,
                on_close: Rc::new(|_, _| {}),
            })
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.hover_tab(0, *hovered, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.active = 0;
                    this.reset_block_selection();
                    this.focus_content(window, cx);
                    cx.notify();
                }),
            )
            .into_any_element(),
        );
        let this = cx.entity().downgrade();
        for (i, tab) in self.tabs.iter().enumerate() {
            let active = self.active == i + 1;
            let modified = tab.doc.as_ref().is_some_and(|d| d.is_modified);
            let tab_look = tab_metrics(style, active, self.hovered_tab == Some(i + 1), p, p.background);
            let closer = this.clone();
            let title = if modified { format!("{} *", tab.name) } else { tab.name.clone() };
            slots.push(
                tab_slot(TabSlot {
                    ids: [("runbook-tab", i).into(), ("runbook-tab-box", i).into(), ("runbook-tab-close", i).into()],
                    selectors: [format!("runbook-tab-{i}"), format!("runbook-tab-close-{i}")],
                    look: tab_look,
                    style,
                    width: None,
                    lead: div().into_any_element(),
                    title: title.into(),
                    trail: None,
                    close_tooltip: Some("Close tab"),
                    on_close: Rc::new(move |_, cx| {
                        let _ = closer.update(cx, |s, cx| s.close_tab(i, cx));
                    }),
                })
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.hover_tab(i + 1, *hovered, cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        this.active = i + 1;
                        this.reset_block_selection();
                        this.focus_content(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        let list = div()
            .id("runbook-tab-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_row()
            .items_stretch()
            .overflow_x_scroll()
            .pl(px(pad))
            .children(slots);
        let row = div().size_full().flex().flex_row().items_center().child(list).child(self.caption_close(p, cx));
        tab_frame(style, STRIP_HEIGHT, p, row)
    }

    fn hover_tab(&mut self, slot: usize, hovered: bool, cx: &mut Context<Self>) {
        let next = if hovered {
            Some(slot)
        } else if self.hovered_tab == Some(slot) {
            None
        } else {
            self.hovered_tab
        };
        if next != self.hovered_tab {
            self.hovered_tab = next;
            cx.notify();
        }
    }
}

impl Render for RunbookSidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut look = self.look(window);
        self.follow_settings(&mut look);
        let p = cx.global::<Theme>().palette();
        let measured = self.width.clone();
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
        self.follow_find(cx);
        let body = if self.active == 0 { self.files_tab(&look, p, cx) } else { self.document_tab(&look, p, window, cx) };
        // `Material` with the border at 60% of the input border, radius 8.
        div()
            .id("runbook-sidebar")
            .debug_selector(|| "runbook-sidebar".to_string())
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if this.on_key(e, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(sizer)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(p.input_border.with_alpha(0.6).hsla())
                    .bg(p.background.hsla())
                    .child(self.tab_bar(&look, p, cx))
                    .child(div().flex_1().min_h_0().child(body)),
            )
    }
}

/// A small icon button of the toolbars (`_SidebarToolbarButton`): 24 by 24,
/// the icon at 72% of the text colour, red when it deletes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tool_button(
    id: &'static str,
    icon: IconName,
    icon_size: f32,
    tooltip: &'static str,
    enabled: bool,
    danger: bool,
    p: &'static AppPalette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let idle = if enabled {
        if danger { p.dim_text(0.72) } else { p.text.with_alpha(0.72) }
    } else {
        p.text.with_alpha(0.28)
    };
    let hover_bg = if danger { p.error.with_alpha(0.18) } else { p.primary_text().with_alpha(0.1) };
    let button = div()
        .id(id)
        .debug_selector(move || id.to_string())
        .flex_shrink_0()
        .w(px(24.0))
        .h(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .tooltip(dart_tooltip(tooltip))
        .child(svg().path(icon.path()).size(px(icon_size)).text_color(idle.hsla()));
    if enabled {
        button.cursor_pointer().hover(move |s| s.bg(hover_bg.hsla())).on_click(move |_: &ClickEvent, window, cx| on_click(window, cx))
    } else {
        button
    }
}
