//! The Files tab: the runbook folder as a tree, its toolbar, its keys and its
//! menus (`interactive_runbook_sidebar_files.dart`, `_view.dart`
//! `_buildFilesTab`).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, svg,
};
use nexus_core::runbook::tree::{self, FileIcon, Pasted, TreeNode};

use crate::assets::IconName;
use crate::runbook::name_dialog::{NameDialog, NameSpec};
use crate::runbook::sidebar::{Look, MONO, RunbookSidebar, tool_button};
use crate::shell::toast::ToastKind;
use crate::theme::palette::AppPalette;
use crate::widgets::app_dialog::{ConfirmSpec, app_confirm};
use crate::widgets::menu::{MenuItem, show_popup_menu};

/// Narrowest files toolbar that still fits the path and all its buttons on one line.
const ONE_LINE_WIDTH: f32 = 380.0;

pub(crate) fn file_icon(name: &str) -> IconName {
    match tree::icon_kind(name) {
        FileIcon::Notebook => IconName::MenuBookRounded,
        FileIcon::Markdown => IconName::DescriptionOutlined,
        FileIcon::Word => IconName::ArticleOutlined,
        FileIcon::Script => IconName::Terminal,
        FileIcon::Other => IconName::InsertDriveFileOutlined,
    }
}

impl RunbookSidebar {
    // ---- the tree ----

    /// `_loadFiles`.
    pub fn reload(&mut self) {
        self.nodes = tree::scan(&self.root, &self.expanded);
    }

    fn is_root(&self, path: &Path) -> bool {
        tree::normalize(path) == tree::normalize(&self.root)
    }

    /// `_selectedNodeIndex`: the row of the selected file, else of the selected folder.
    pub fn selected_index(&self) -> Option<usize> {
        if let Some(file) = &self.sel_file {
            let key = tree::normalize(file);
            if let Some(i) = self.nodes.iter().position(|n| !n.is_dir && tree::normalize(&n.path) == key) {
                return Some(i);
            }
        }
        if let Some(dir) = &self.sel_dir
            && !self.is_root(dir)
        {
            let key = tree::normalize(dir);
            return self.nodes.iter().position(|n| n.is_dir && tree::normalize(&n.path) == key);
        }
        None
    }

    fn select_path(&mut self, node: &TreeNode) {
        if node.is_dir {
            self.sel_dir = Some(node.path.clone());
            self.sel_file = None;
        } else {
            self.sel_file = Some(node.path.clone());
            self.sel_dir = None;
        }
    }

    /// `_selectNodeAtIndex`.
    pub fn select_node(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(node) = self.nodes.get(index).cloned() else { return };
        self.select_path(&node);
        self.files_scroll.scroll_to_item(index);
        cx.notify();
    }

    fn select_root(&mut self, cx: &mut Context<Self>) {
        self.sel_dir = Some(self.root.clone());
        self.sel_file = None;
        cx.notify();
    }

    /// `_toggleFolder`.
    fn toggle_folder(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(node) = self.nodes.get(index).cloned() else { return };
        let key = tree::normalize(&node.path);
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
        self.select_path(&node);
        self.reload();
        cx.notify();
    }

    /// `_collapseAllFolders`.
    fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.expanded.clear();
        self.sel_dir = Some(self.root.clone());
        self.sel_file = None;
        self.reload();
        cx.notify();
    }

    /// `_targetCreationDirectory`.
    fn target_dir(&self) -> PathBuf {
        if let Some(dir) = &self.sel_dir
            && dir.is_dir()
        {
            return dir.clone();
        }
        if let Some(file) = &self.sel_file
            && let Some(parent) = file.parent()
            && parent.is_dir()
        {
            return parent.to_path_buf();
        }
        self.root.clone()
    }

    pub fn can_operate(&self) -> bool {
        if let Some(file) = &self.sel_file {
            return file.is_file();
        }
        if let Some(dir) = &self.sel_dir {
            return !self.is_root(dir) && dir.is_dir();
        }
        false
    }

    pub fn can_delete(&self) -> bool {
        self.can_operate()
    }

    pub fn can_paste(&self) -> bool {
        self.clip.as_ref().is_some_and(|(p, _)| p.exists())
    }

    // ---- keys ----

    /// `_handleFilesKey` and the shortcuts of the tab.
    pub(crate) fn files_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        let ctrl = m.control || m.platform;
        if ctrl && !m.alt && !m.shift {
            match key {
                "x" if self.can_operate() => {
                    self.cut_selection(cx);
                    return true;
                }
                "c" if self.can_operate() => {
                    self.copy_selection(cx);
                    return true;
                }
                "v" if self.can_paste() => {
                    self.paste_selection(cx);
                    return true;
                }
                _ => {}
            }
        }
        match key {
            "f2" if !ctrl && !m.alt && self.can_operate() => {
                self.prompt_rename(window, cx);
                return true;
            }
            "delete" if !ctrl && !m.alt && self.can_delete() => {
                self.delete_selection(window, cx);
                return true;
            }
            _ => {}
        }
        if ctrl || m.alt {
            return false;
        }
        match (key, m.shift) {
            ("j" | "down", _) => self.move_cursor(1, cx),
            ("k" | "up", _) => self.move_cursor(-1, cx),
            ("h" | "left", _) => self.navigate_left(cx),
            ("l" | "right", _) => self.navigate_right(window, cx),
            ("enter", _) => {
                // A tab closed by `:q` leaves its Enter behind (500 ms): not used here.
                self.open_selected(window, cx);
            }
            ("a", false) => self.prompt_new_file(None, window, cx),
            ("a", true) => self.prompt_new_folder(None, window, cx),
            ("r", false) => {
                if self.can_operate() {
                    self.prompt_rename(window, cx);
                }
            }
            ("d", false) => {
                if self.can_delete() {
                    self.delete_selection(window, cx);
                }
            }
            ("home", _) => self.jump_to(0, cx),
            ("end", _) => self.jump_to(self.nodes.len().wrapping_sub(1), cx),
            _ => return false,
        }
        true
    }

    /// `_moveCursorInTree`.
    fn move_cursor(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.nodes.is_empty() {
            return;
        }
        let last = self.nodes.len() - 1;
        let target = match self.selected_index() {
            None if delta > 0 => 0,
            None => last,
            Some(i) => (i as isize + delta).clamp(0, last as isize) as usize,
        };
        self.select_node(target, cx);
    }

    /// `_jumpTreeTo`.
    fn jump_to(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.nodes.is_empty() {
            return;
        }
        self.select_node(index.min(self.nodes.len() - 1), cx);
    }

    /// `_navigateTreeLeft`.
    fn navigate_left(&mut self, cx: &mut Context<Self>) {
        if self.nodes.is_empty() {
            return;
        }
        let Some(i) = self.selected_index() else {
            self.select_node(0, cx);
            return;
        };
        let node = self.nodes[i].clone();
        if node.is_dir && node.expanded {
            self.toggle_folder(i, cx);
        } else if node.depth > 0
            && let Some(parent) = (0..i).rev().find(|j| self.nodes[*j].is_dir && self.nodes[*j].depth == node.depth - 1)
        {
            self.select_node(parent, cx);
        }
    }

    /// `_navigateTreeRight`.
    fn navigate_right(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.nodes.is_empty() {
            return;
        }
        let Some(i) = self.selected_index() else {
            self.select_node(0, cx);
            return;
        };
        let node = self.nodes[i].clone();
        if node.is_dir {
            if !node.expanded {
                self.toggle_folder(i, cx);
            } else if self.nodes.get(i + 1).is_some_and(|next| next.depth > node.depth) {
                self.select_node(i + 1, cx);
            }
        } else {
            self.open_selected(window, cx);
        }
    }

    /// `_openSelectedFile`.
    pub fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.selected_index() {
            let node = self.nodes[i].clone();
            if node.is_dir {
                self.toggle_folder(i, cx);
            } else if node.path.is_file() {
                self.open_file(&node.path, window, cx);
            }
            return;
        }
        if let Some(file) = self.sel_file.clone() {
            if file.is_file() {
                self.open_file(&file, window, cx);
            }
        } else if let Some(dir) = self.sel_dir.clone() {
            let key = tree::normalize(&dir);
            if let Some(i) = self.nodes.iter().position(|n| n.is_dir && tree::normalize(&n.path) == key) {
                self.toggle_folder(i, cx);
            }
        }
    }

    // ---- clipboard ----

    fn cut_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.sel_file.clone().or_else(|| self.sel_dir.clone()) {
            self.clip = Some((path, true));
            cx.notify();
        }
    }

    fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.sel_file.clone().or_else(|| self.sel_dir.clone()) {
            self.clip = Some((path, false));
            cx.notify();
        }
    }

    /// `_pasteSelection`.
    pub fn paste_selection(&mut self, cx: &mut Context<Self>) {
        let Some((source, cut)) = self.clip.clone() else { return };
        if !source.exists() {
            return;
        }
        let is_dir = source.is_dir();
        match tree::paste(&source, &self.target_dir(), cut) {
            Ok(Pasted::Refused) => {}
            Ok(Pasted::Unchanged) => self.clip = None,
            Ok(Pasted::Done(dest)) => {
                if cut {
                    self.after_move(&source, &dest, is_dir);
                    self.clip = None;
                }
                if is_dir {
                    self.sel_dir = Some(dest);
                    self.sel_file = None;
                } else {
                    self.sel_file = Some(dest);
                    self.sel_dir = None;
                }
                self.reload();
            }
            Err(e) => self.toast(e.0, ToastKind::Error, cx),
        }
        cx.notify();
    }

    /// `_updateOpenTabsAfterMoveOrRename`.
    fn after_move(&mut self, old: &Path, new: &Path, is_dir: bool) {
        for tab in &mut self.tabs {
            if let Some(path) = tree::moved_path(old, new, is_dir, &tab.path) {
                tab.name = tree::file_name(&path);
                if let Some(doc) = &mut tab.doc {
                    doc.file_path = path.to_string_lossy().to_string();
                }
                tab.path = path;
            }
        }
    }

    // ---- dialogs ----

    /// `_promptCreateNewFile`: `dir` overrides the selection (the menus know where).
    pub fn prompt_new_file(&mut self, dir: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let dir = dir.unwrap_or_else(|| self.target_dir());
        let spec = NameSpec {
            title: "New Nexus Notebook",
            icon: IconName::NoteAddOutlined,
            note: format!("Location: {}", dir.display()),
            value: String::new(),
            placeholder: "e.g. checklist",
            suffix: Some(".nxnb"),
            ok_label: "Create",
            input_key: "runbook_new_file_input",
        };
        let this = cx.entity().downgrade();
        NameDialog::open(window, cx, spec, move |name, window, cx| {
            let dir = dir.clone();
            let _ = this.update(cx, |s, cx| match tree::create_notebook(&dir, &name) {
                Ok(path) => {
                    s.expanded.insert(tree::normalize(&dir));
                    s.reload();
                    s.open_file(&path, window, cx);
                }
                Err(e) => s.toast(e.0, ToastKind::Error, cx),
            });
        });
    }

    /// `_promptCreateNewFolder`.
    pub fn prompt_new_folder(&mut self, dir: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let dir = dir.unwrap_or_else(|| self.target_dir());
        let spec = NameSpec {
            title: "New Folder",
            icon: IconName::CreateNewFolderOutlined,
            note: format!("Location: {}", dir.display()),
            value: String::new(),
            placeholder: "Folder name",
            suffix: None,
            ok_label: "Create",
            input_key: "runbook_new_folder_input",
        };
        let this = cx.entity().downgrade();
        NameDialog::open(window, cx, spec, move |name, _, cx| {
            let dir = dir.clone();
            let _ = this.update(cx, |s, cx| match tree::create_folder(&dir, &name) {
                Ok(path) => {
                    s.expanded.insert(tree::normalize(&dir));
                    s.sel_dir = Some(path);
                    s.sel_file = None;
                    s.reload();
                    cx.notify();
                }
                Err(e) => s.toast(e.0, ToastKind::Error, cx),
            });
        });
    }

    /// `_promptRenameSelection`.
    pub fn prompt_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_operate() {
            return;
        }
        let is_dir = self.sel_dir.is_some();
        let Some(path) = self.sel_dir.clone().or_else(|| self.sel_file.clone()) else { return };
        let name = tree::file_name(&path);
        let ext = if is_dir { String::new() } else { tree::extension(&name) };
        let base = if !is_dir && !ext.is_empty() && name.ends_with(&ext) { name[..name.len() - ext.len()].to_string() } else { name.clone() };
        let spec = NameSpec {
            title: if is_dir { "Rename Folder" } else { "Rename File" },
            icon: IconName::EditOutlined,
            note: format!("Current: {name}"),
            value: if is_dir { name } else { base },
            placeholder: "New name",
            suffix: None,
            ok_label: "Rename",
            input_key: "runbook_rename_input",
        };
        let this = cx.entity().downgrade();
        NameDialog::open(window, cx, spec, move |typed, _, cx| {
            let path = path.clone();
            let _ = this.update(cx, |s, cx| match tree::rename(&path, &typed) {
                Ok(Some(new)) => {
                    s.after_move(&path, &new, is_dir);
                    if is_dir {
                        s.sel_dir = Some(new);
                        s.sel_file = None;
                    } else {
                        s.sel_file = Some(new);
                        s.sel_dir = None;
                    }
                    s.reload();
                    cx.notify();
                }
                Ok(None) => {}
                Err(e) => s.toast(e.0, ToastKind::Error, cx),
            });
        });
    }

    /// `_deleteCurrentSelection`: asks first.
    pub fn delete_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_delete() {
            return;
        }
        let is_file = self.sel_file.is_some();
        let Some(path) = self.sel_file.clone().or_else(|| self.sel_dir.clone()) else { return };
        let name = tree::file_name(&path);
        let spec = if is_file {
            ConfirmSpec::new("Delete File", format!("Are you sure you want to delete \"{name}\"?"))
        } else {
            ConfirmSpec::new("Delete Folder", format!("Are you sure you want to delete folder \"{name}\" and all its contents?"))
        }
        .confirm_label("Delete")
        .danger()
        .icon(IconName::DeleteOutlineRounded);
        let this = cx.entity().downgrade();
        app_confirm(window, cx, spec, move |ok, _, cx| {
            if !ok {
                return;
            }
            let path = path.clone();
            let _ = this.update(cx, |s, cx| s.delete_confirmed(&path, is_file, cx));
        });
    }

    pub(crate) fn delete_confirmed(&mut self, path: &Path, is_file: bool, cx: &mut Context<Self>) {
        let result = if is_file { tree::delete_file(path) } else { tree::delete_folder(path) };
        if let Err(e) = result {
            self.toast(e.0, ToastKind::Error, cx);
            return;
        }
        if is_file {
            let key = tree::normalize(path);
            if let Some(i) = self.tabs.iter().position(|t| tree::normalize(&t.path) == key) {
                self.close_tab(i, cx);
            }
            if self.sel_file.as_ref().is_some_and(|f| tree::normalize(f) == key) {
                self.sel_file = None;
            }
        } else {
            // The tab that was shown stays shown, where it now is.
            let shown = self.active.checked_sub(1).and_then(|i| self.tabs.get(i)).map(|t| tree::normalize(&t.path));
            self.tabs.retain(|t| !tree::is_within(path, &t.path));
            self.active = shown.and_then(|key| self.tabs.iter().position(|t| tree::normalize(&t.path) == key)).map_or(0, |i| i + 1);
            self.expanded.remove(&tree::normalize(path));
            self.sel_dir = Some(self.root.clone());
            self.sel_file = None;
            self.reset_block_selection();
        }
        self.reload();
        cx.notify();
    }

    /// `_chooseNotebookFolder`: the folder picker; the sidebar follows the setting.
    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Use This Folder".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(folder) = paths.into_iter().next() else { return };
            let text = folder.display().to_string();
            if text.trim().is_empty() {
                return;
            }
            let _ = this.update(cx, |s, cx| {
                s.write_settings(cx, move |settings| settings.runbook_folder = text.clone());
                cx.notify();
            });
        })
        .detach();
    }

    // ---- menus ----

    fn menu_action(
        label: &'static str,
        shortcut: Option<&'static str>,
        danger: bool,
        this: &gpui::WeakEntity<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> MenuItem {
        let this = this.clone();
        let run = Rc::new(run);
        MenuItem::Action {
            label: label.into(),
            icon: None,
            shortcut,
            enabled: true,
            danger,
            on_click: Rc::new(move |window, cx| {
                let this = this.clone();
                let run = run.clone();
                // The menu is a modal: what opens a dialog waits until it is gone.
                window.defer(cx, move |window, cx| {
                    let _ = this.update(cx, |s, cx| run(s, window, cx));
                });
            }),
        }
    }

    /// `_showContextMenuForNode`.
    fn node_menu(&mut self, index: usize, position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(node) = self.nodes.get(index).cloned() else { return };
        self.select_path(&node);
        cx.notify();
        let this = cx.entity().downgrade();
        let mut items: Vec<MenuItem> = Vec::new();
        if node.is_dir {
            let (a, b) = (node.path.clone(), node.path.clone());
            items.push(Self::menu_action("New File", Some("A"), false, &this, move |s, w, cx| {
                s.expanded.insert(tree::normalize(&a));
                s.prompt_new_file(Some(a.clone()), w, cx);
            }));
            items.push(Self::menu_action("New Folder", Some("Shift+A"), false, &this, move |s, w, cx| {
                s.expanded.insert(tree::normalize(&b));
                s.prompt_new_folder(Some(b.clone()), w, cx);
            }));
        } else {
            let path = node.path.clone();
            items.push(Self::menu_action("Open", Some("Enter"), false, &this, move |s, w, cx| s.open_file(&path, w, cx)));
        }
        let mut edit: Vec<MenuItem> = Vec::new();
        if self.can_operate() {
            edit.push(Self::menu_action("Cut", Some("Ctrl+X"), false, &this, |s, _, cx| s.cut_selection(cx)));
            edit.push(Self::menu_action("Copy", Some("Ctrl+C"), false, &this, |s, _, cx| s.copy_selection(cx)));
        }
        if self.can_paste() {
            edit.push(Self::menu_action("Paste", Some("Ctrl+V"), false, &this, |s, _, cx| s.paste_selection(cx)));
        }
        if self.can_operate() {
            edit.push(Self::menu_action("Rename", Some("F2"), false, &this, |s, w, cx| s.prompt_rename(w, cx)));
        }
        let mut groups = vec![items, edit];
        if self.can_delete() {
            groups.push(vec![Self::menu_action("Delete", Some("Del"), true, &this, |s, w, cx| s.delete_selection(w, cx))]);
        }
        show_popup_menu(window, cx, position, with_dividers(groups));
    }

    /// `_showContextMenuForBackground`: new items always go in the root folder.
    fn background_menu(&mut self, position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let root = self.root.clone();
        let root2 = self.root.clone();
        let mut groups = vec![vec![
            Self::menu_action("New File", Some("A"), false, &this, move |s, w, cx| s.prompt_new_file(Some(root.clone()), w, cx)),
            Self::menu_action("New Folder", Some("Shift+A"), false, &this, move |s, w, cx| s.prompt_new_folder(Some(root2.clone()), w, cx)),
        ]];
        if self.can_paste() {
            groups.push(vec![Self::menu_action("Paste", Some("Ctrl+V"), false, &this, |s, _, cx| s.paste_selection(cx))]);
        }
        groups.push(vec![Self::menu_action("Refresh", None, false, &this, |s, _, cx| {
            s.reload();
            cx.notify();
        })]);
        show_popup_menu(window, cx, position, with_dividers(groups));
    }

    // ---- drawing ----

    pub(crate) fn files_tab(&mut self, _look: &Look, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let width = self.width.get();
        let this = cx.entity().downgrade();
        let _ = this;
        let weak = cx.entity().downgrade();
        let act = move |f: fn(&mut RunbookSidebar, &mut Window, &mut Context<RunbookSidebar>)| {
            let weak = weak.clone();
            move |window: &mut Window, cx: &mut App| {
                let weak = weak.clone();
                // A button may open a dialog: not while the page is being updated.
                window.defer(cx, move |window, cx| {
                    let _ = weak.update(cx, |s, cx| f(s, window, cx));
                });
            }
        };
        let can_operate = self.can_operate();
        let can_delete = self.can_delete();
        let can_paste = self.can_paste();
        let delete_tip = if self.sel_file.is_some() {
            "Delete File"
        } else if can_delete {
            "Delete Folder"
        } else {
            "Delete"
        };
        let divider = || div().w(px(1.0)).h(px(14.0)).mx(px(3.0)).flex_shrink_0().bg(p.input_border.with_alpha(0.35).hsla());
        let buttons: Vec<AnyElement> = vec![
            tool_button("runbook_choose_folder_button", IconName::FolderOutlined, 15.0, "Choose Notebook Folder…", true, false, p, act(|s, _, cx| s.choose_folder(cx))).into_any_element(),
            divider().into_any_element(),
            tool_button("runbook_toolbar_new_file", IconName::NoteAddOutlined, 14.5, "New File", true, false, p, act(|s, w, cx| s.prompt_new_file(None, w, cx))).into_any_element(),
            tool_button("runbook_toolbar_new_folder", IconName::CreateNewFolderOutlined, 14.5, "New Folder", true, false, p, act(|s, w, cx| s.prompt_new_folder(None, w, cx))).into_any_element(),
            divider().into_any_element(),
            tool_button("runbook_toolbar_cut_button", IconName::ContentCut, 14.0, "Cut (Ctrl+X)", can_operate, false, p, act(|s, _, cx| s.cut_selection(cx))).into_any_element(),
            tool_button("runbook_toolbar_copy_button", IconName::CopyRounded, 14.0, "Copy (Ctrl+C)", can_operate, false, p, act(|s, _, cx| s.copy_selection(cx))).into_any_element(),
            tool_button("runbook_toolbar_paste_button", IconName::Paste, 14.0, "Paste (Ctrl+V)", can_paste, false, p, act(|s, _, cx| s.paste_selection(cx))).into_any_element(),
            tool_button("runbook_toolbar_rename_button", IconName::EditOutlined, 14.5, "Rename (F2)", can_operate, false, p, act(|s, w, cx| s.prompt_rename(w, cx))).into_any_element(),
            tool_button("runbook_toolbar_delete_button", IconName::DeleteOutlineRounded, 14.5, delete_tip, can_delete, true, p, act(|s, w, cx| s.delete_selection(w, cx))).into_any_element(),
            divider().into_any_element(),
            tool_button("runbook_toolbar_refresh", IconName::Refresh, 15.0, "Refresh", true, false, p, act(|s, _, cx| {
                s.reload();
                cx.notify();
            }))
            .into_any_element(),
            tool_button("runbook_toolbar_collapse", IconName::UnfoldLessRounded, 15.0, "Collapse Folders", true, false, p, act(|s, _, cx| s.collapse_all(cx))).into_any_element(),
        ];
        let path_text = self.root.display().to_string();
        let selected_root = self.sel_dir.as_ref().is_some_and(|d| self.is_root(d));
        let _ = selected_root;
        let path = div()
            .id("runbook-path")
            .debug_selector(|| "runbook-path".to_string())
            .flex_1()
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.select_root(cx)))
            .child(svg().path(IconName::FolderRounded.path()).size(px(15.0)).flex_shrink_0().mr(px(6.0)).text_color(p.accent.hsla()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(MONO)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text.with_alpha(0.85).hsla())
                    .child(path_text),
            );
        let toolbar = div()
            .flex_shrink_0()
            .px(px(10.0))
            .py(px(6.0))
            .bg(p.surface.with_alpha(0.5).hsla())
            .border_b_1()
            .border_color(p.input_border.with_alpha(0.5).hsla())
            .map(|d| {
                if width >= ONE_LINE_WIDTH {
                    d.flex().flex_row().items_center().child(path).child(div().w(px(4.0))).children(buttons)
                } else {
                    d.flex()
                        .flex_col()
                        .child(div().flex().flex_row().child(path))
                        .child(div().mt(px(4.0)).flex().flex_row().flex_wrap().items_center().gap_y(px(2.0)).children(buttons))
                }
            });
        let rows: Vec<AnyElement> = if self.nodes.is_empty() {
            Vec::new()
        } else {
            (0..self.nodes.len()).map(|i| self.node_row(i, p, cx)).collect()
        };
        let tree: AnyElement = if rows.is_empty() {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .font_family(MONO)
                .text_size(px(12.0))
                .text_color(p.dim_text(0.6).hsla())
                .child("No runbook documents found.")
                .into_any_element()
        } else {
            div().id("runbook-tree-scroll").size_full().overflow_y_scroll().track_scroll(&self.files_scroll).flex().flex_col().children(rows).into_any_element()
        };
        let area = div()
            .id("runbook_files_tree_area")
            .debug_selector(|| "runbook_files_tree_area".to_string())
            .flex_1()
            .min_h_0()
            // A click on empty space goes back to the root folder, so the
            // toolbar's New File / New Folder create there.
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.select_root(cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.background_menu(e.position, window, cx);
                }),
            )
            .child(tree);
        div().size_full().flex().flex_col().child(toolbar).child(area).into_any_element()
    }

    fn node_row(&self, i: usize, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let node = &self.nodes[i];
        let selected = self.selected_index() == Some(i);
        let cut = self.clip.as_ref().is_some_and(|(path, is_cut)| *is_cut && tree::normalize(path) == tree::normalize(&node.path));
        let indent = 10.0 + node.depth as f32 * 16.0;
        let name = node.name.clone();
        let color = if selected { p.primary } else { p.text };
        let lead: AnyElement = if node.is_dir {
            div()
                .flex()
                .flex_row()
                .items_center()
                .child(
                    svg()
                        .path(if node.expanded { IconName::KeyboardArrowDown } else { IconName::KeyboardArrowRight }.path())
                        .size(px(16.0))
                        .text_color(p.text.with_alpha(0.7).hsla()),
                )
                .child(div().w(px(4.0)))
                .child(svg().path(if node.expanded { IconName::FolderOpen } else { IconName::Folder }.path()).size(px(16.0)).text_color(p.accent.hsla()))
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_row()
                .items_center()
                .child(div().w(px(4.0)))
                .child(svg().path(file_icon(&node.name).path()).size(px(16.0)).text_color(if selected { p.primary } else { p.text.with_alpha(0.8) }.hsla()))
                .into_any_element()
        };
        let is_dir = node.is_dir;
        let path = node.path.clone();
        div()
            .id(("runbook-node", i))
            .debug_selector({
                let key = format!("file_tree_node_{}", node.name);
                move || key
            })
            .w_full()
            .flex_shrink_0()
            .pl(px(indent))
            .pr(px(6.0))
            .py(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .border_b_1()
            .border_color(p.input_border.with_alpha(0.25).hsla())
            .cursor_pointer()
            .when(selected, |d| d.bg(p.primary.with_alpha(0.15).hsla()))
            .when(!selected, |d| d.hover(|s| s.bg(p.primary.with_alpha(0.08).hsla())))
            .opacity(if cut { 0.45 } else { 1.0 })
            .child(lead)
            .child(div().w(px(8.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(MONO)
                    .text_size(px(13.0))
                    .font_weight(if selected || is_dir { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(color.hsla())
                    .child(SharedString::from(name)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    let Some(node) = this.nodes.get(i).cloned() else { return };
                    this.select_path(&node);
                    if is_dir {
                        // `onTap` toggles the folder; the second click of a double click toggles it back, as in Dart.
                        this.toggle_folder(i, cx);
                    } else if e.click_count >= 2 && path.is_file() {
                        this.open_file(&path, window, cx);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.node_menu(i, e.position, window, cx);
                }),
            )
            .into_any_element()
    }
}

/// `_menuWithDividers`: one divider between the groups that are not empty.
fn with_dividers(groups: Vec<Vec<MenuItem>>) -> Vec<MenuItem> {
    let mut out: Vec<MenuItem> = Vec::new();
    for group in groups {
        if group.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(MenuItem::Divider);
        }
        out.extend(group);
    }
    out
}
