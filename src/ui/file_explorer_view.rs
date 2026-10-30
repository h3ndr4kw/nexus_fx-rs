use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::models::file_explorer_models::{
    ExplorerNodeTarget, FileExplorerItem, FileTransferProgress, PaneSide, TableColumnFilter,
    TableColumnKey,
};
use crate::models::session_models::{SessionProfile, SessionProtocol};
use crate::services::file_explorer_service::FileExplorerService;
use crate::services::session_manager::SessionManager;
use crate::ui::widgets::fuzzy_searchable_dropdown::FuzzyDropdownState;

#[derive(Debug, Clone)]
pub struct TextEditorModalState {
    pub path: String,
    pub target: ExplorerNodeTarget,
    pub original_content: String,
    pub current_content: String,
    pub is_dirty: bool,
    pub is_view_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewItemKind {
    File,
    Folder,
}

#[derive(Debug, Clone)]
pub struct NewItemModalState {
    pub kind: NewItemKind,
    pub name_input: String,
    pub target_path: String,
}

#[derive(Debug, Clone)]
pub struct PaneController {
    pub side: PaneSide,
    pub target_dropdown: FuzzyDropdownState<ExplorerNodeTarget>,
    pub current_path: String,
    pub items: Vec<FileExplorerItem>,
    pub cursor_index: usize,
    pub selected_paths: HashSet<String>,
    pub column_filters: HashMap<TableColumnKey, TableColumnFilter>,
    pub name_filter: String,
    pub history_back: Vec<String>,
    pub history_forward: Vec<String>,
    pub is_loading: bool,
    pub error_message: Option<String>,
    pub open_column_filter_dialog: Option<TableColumnKey>,
}

impl PaneController {
    pub fn new(
        side: PaneSide,
        targets: Vec<ExplorerNodeTarget>,
        default_target: ExplorerNodeTarget,
    ) -> Self {
        let dropdown_id = match side {
            PaneSide::Left => "explorer_left_target",
            PaneSide::Right => "explorer_right_target",
        };
        let target_dropdown = FuzzyDropdownState::new(
            dropdown_id,
            targets,
            Some(default_target),
            |t| t.display_label(),
            "Select Target",
        );

        let initial_path = std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| ".".to_string());

        let mut pane = Self {
            side,
            target_dropdown,
            current_path: initial_path,
            items: Vec::new(),
            cursor_index: 0,
            selected_paths: HashSet::new(),
            column_filters: HashMap::new(),
            name_filter: String::new(),
            history_back: Vec::new(),
            history_forward: Vec::new(),
            is_loading: false,
            error_message: None,
            open_column_filter_dialog: None,
        };
        pane.refresh_items();
        pane
    }

    pub fn current_target(&self) -> ExplorerNodeTarget {
        self.target_dropdown
            .selected_item
            .clone()
            .unwrap_or_else(ExplorerNodeTarget::local)
    }

    pub fn refresh_items(&mut self) {
        self.is_loading = true;
        self.error_message = None;

        let target = self.current_target();
        if target.is_local {
            match FileExplorerService::list_local(Path::new(&self.current_path), "") {
                Ok(items) => {
                    self.items = items;
                    self.is_loading = false;
                }
                Err(err) => {
                    self.error_message = Some(format!("Failed to list directory: {}", err));
                    self.is_loading = false;
                }
            }
        } else {
            // Remote listing fallback placeholder or remote items
            self.items = vec![FileExplorerItem::parent_dir("/")];
            self.is_loading = false;
        }

        let total_displayed = self.filtered_items().len();
        if self.cursor_index >= total_displayed && total_displayed > 0 {
            self.cursor_index = total_displayed - 1;
        }
    }

    pub fn filtered_items(&self) -> Vec<FileExplorerItem> {
        let mut list: Vec<FileExplorerItem> = self
            .items
            .iter()
            .filter(|item| {
                if item.is_parent_dir() {
                    return true;
                }
                if !self.name_filter.trim().is_empty() {
                    let q = self.name_filter.trim().to_lowercase();
                    if !item.name.to_lowercase().contains(&q) {
                        return false;
                    }
                }
                for (col, filter) in &self.column_filters {
                    let val = match col {
                        TableColumnKey::Name => &item.name,
                        TableColumnKey::Size => &item.modified, // size fallback or string
                        TableColumnKey::Modified => &item.modified,
                    };
                    if !filter.matches(val) {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect();

        // Sort items if sort filter is active
        for (col, filter) in &self.column_filters {
            if filter.is_sorted {
                let asc = filter.sort_ascending;
                match col {
                    TableColumnKey::Name => {
                        list.sort_by(|a, b| {
                            if a.is_parent_dir() {
                                return std::cmp::Ordering::Less;
                            }
                            if b.is_parent_dir() {
                                return std::cmp::Ordering::Greater;
                            }
                            if a.is_dir != b.is_dir {
                                return b.is_dir.cmp(&a.is_dir);
                            }
                            if asc {
                                a.name.to_lowercase().cmp(&b.name.to_lowercase())
                            } else {
                                b.name.to_lowercase().cmp(&a.name.to_lowercase())
                            }
                        });
                    }
                    TableColumnKey::Size => {
                        list.sort_by(|a, b| {
                            if a.is_parent_dir() {
                                return std::cmp::Ordering::Less;
                            }
                            if b.is_parent_dir() {
                                return std::cmp::Ordering::Greater;
                            }
                            if a.is_dir != b.is_dir {
                                return b.is_dir.cmp(&a.is_dir);
                            }
                            if asc {
                                a.size.cmp(&b.size)
                            } else {
                                b.size.cmp(&a.size)
                            }
                        });
                    }
                    TableColumnKey::Modified => {
                        list.sort_by(|a, b| {
                            if a.is_parent_dir() {
                                return std::cmp::Ordering::Less;
                            }
                            if b.is_parent_dir() {
                                return std::cmp::Ordering::Greater;
                            }
                            if asc {
                                a.modified_date_time.cmp(&b.modified_date_time)
                            } else {
                                b.modified_date_time.cmp(&a.modified_date_time)
                            }
                        });
                    }
                }
                break;
            }
        }

        list
    }

    pub fn move_cursor(&mut self, delta: isize) {
        let total = self.filtered_items().len();
        if total == 0 {
            self.cursor_index = 0;
            return;
        }
        let cur = self.cursor_index as isize;
        let next = (cur + delta).clamp(0, total as isize - 1);
        self.cursor_index = next as usize;
    }

    pub fn cursor_item(&self) -> Option<FileExplorerItem> {
        let items = self.filtered_items();
        items.get(self.cursor_index).cloned()
    }

    pub fn toggle_select_cursor(&mut self) {
        if let Some(item) = self.cursor_item() {
            if item.is_parent_dir() {
                return;
            }
            if self.selected_paths.contains(&item.path) {
                self.selected_paths.remove(&item.path);
            } else {
                self.selected_paths.insert(item.path);
            }
        }
    }

    pub fn select_range_to(&mut self, target_idx: usize) {
        let items = self.filtered_items();
        let total = items.len();
        if total == 0 {
            return;
        }
        let start = self.cursor_index.min(target_idx).min(total - 1);
        let end = self.cursor_index.max(target_idx).min(total - 1);

        for item in &items[start..=end] {
            if !item.is_parent_dir() {
                self.selected_paths.insert(item.path.clone());
            }
        }
        self.cursor_index = target_idx.min(total - 1);
    }

    pub fn select_all(&mut self) {
        for item in self.filtered_items() {
            if !item.is_parent_dir() {
                self.selected_paths.insert(item.path);
            }
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected_paths.clear();
    }

    pub fn get_active_selection_or_cursor(&self) -> Vec<FileExplorerItem> {
        if !self.selected_paths.is_empty() {
            self.items
                .iter()
                .filter(|it| self.selected_paths.contains(&it.path) && !it.is_parent_dir())
                .cloned()
                .collect()
        } else if let Some(item) = self.cursor_item() {
            if !item.is_parent_dir() {
                vec![item]
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        }
    }

    pub fn navigate_to(&mut self, path: &str) {
        if self.current_path != path {
            self.history_back.push(self.current_path.clone());
            self.history_forward.clear();
        }
        self.current_path = path.to_string();
        self.clear_selection();
        self.cursor_index = 0;
        self.refresh_items();
    }

    pub fn navigate_up(&mut self) {
        let path = PathBuf::from(&self.current_path);
        if let Some(parent) = path.parent() {
            let p_str = parent.to_string_lossy().to_string();
            if !p_str.is_empty() {
                self.navigate_to(&p_str);
            }
        }
    }

    pub fn navigate_back(&mut self) {
        if let Some(prev) = self.history_back.pop() {
            self.history_forward.push(self.current_path.clone());
            self.current_path = prev;
            self.clear_selection();
            self.cursor_index = 0;
            self.refresh_items();
        }
    }

    pub fn navigate_forward(&mut self) {
        if let Some(next) = self.history_forward.pop() {
            self.history_back.push(self.current_path.clone());
            self.current_path = next;
            self.clear_selection();
            self.cursor_index = 0;
            self.refresh_items();
        }
    }

    pub fn toggle_sort(&mut self, column: TableColumnKey) {
        let entry = self.column_filters.entry(column).or_default();
        if !entry.is_sorted {
            entry.is_sorted = true;
            entry.sort_ascending = true;
        } else if entry.sort_ascending {
            entry.sort_ascending = false;
        } else {
            entry.is_sorted = false;
        }
    }

    pub fn set_checklist_filter(&mut self, column: TableColumnKey, values: HashSet<String>) {
        let entry = self.column_filters.entry(column).or_default();
        entry.selected_values = Some(values);
    }

    pub fn clear_column_filter(&mut self, column: TableColumnKey) {
        if let Some(entry) = self.column_filters.get_mut(&column) {
            entry.selected_values = None;
            entry.is_sorted = false;
        }
    }
}

pub struct FileExplorerViewState {
    pub left_pane: PaneController,
    pub right_pane: PaneController,
    pub active_pane: PaneSide,
    pub is_dual_pane: bool,
    pub status_message: Option<String>,
    pub transfer_progress: Option<FileTransferProgress>,
    pub editor_modal: Option<TextEditorModalState>,
    pub new_item_modal: Option<NewItemModalState>,
    pub delete_confirm_modal: Option<Vec<String>>,
    pub show_help_dialog: bool,
}

impl FileExplorerViewState {
    pub fn new(mgr: &SessionManager) -> Self {
        let targets = Self::build_available_targets(mgr);
        let left_default = targets
            .first()
            .cloned()
            .unwrap_or_else(ExplorerNodeTarget::local);
        let right_default = left_default.clone();

        Self {
            left_pane: PaneController::new(PaneSide::Left, targets.clone(), left_default),
            right_pane: PaneController::new(PaneSide::Right, targets, right_default),
            active_pane: PaneSide::Left,
            is_dual_pane: true,
            status_message: None,
            transfer_progress: None,
            editor_modal: None,
            new_item_modal: None,
            delete_confirm_modal: None,
            show_help_dialog: false,
        }
    }

    pub fn build_available_targets(mgr: &SessionManager) -> Vec<ExplorerNodeTarget> {
        let mut targets = vec![ExplorerNodeTarget::local()];
        for s in mgr.sessions() {
            if s.protocol == SessionProtocol::Ssh {
                let route = mgr.resolve_ssh_route(s).ok();
                let full_label = mgr.get_full_path_label(s);
                targets.push(ExplorerNodeTarget::from_session(
                    s,
                    full_label,
                    route.as_ref().and_then(|r| r.jump_host.clone()),
                    route.as_ref().map(|r| r.jump_port).unwrap_or(22),
                ));
            }
        }
        targets
    }

    pub fn refresh_targets(&mut self, mgr: &SessionManager) {
        let targets = Self::build_available_targets(mgr);
        self.left_pane.target_dropdown.items = targets.clone();
        self.right_pane.target_dropdown.items = targets;
    }

    pub fn open_session_on_right(&mut self, mgr: &SessionManager, session: &SessionProfile) {
        self.refresh_targets(mgr);
        if let Some(found) = self
            .right_pane
            .target_dropdown
            .items
            .iter()
            .find(|t| t.session_id.as_deref() == Some(session.id.as_str()))
            .cloned()
        {
            self.right_pane.target_dropdown.selected_item = Some(found);
            self.right_pane.current_path = ".".to_string();
            self.right_pane.refresh_items();
            self.active_pane = PaneSide::Right;
            self.is_dual_pane = true;
        }
    }

    pub fn active_pane_ref(&self) -> &PaneController {
        match self.active_pane {
            PaneSide::Left => &self.left_pane,
            PaneSide::Right => &self.right_pane,
        }
    }

    pub fn active_pane_mut(&mut self) -> &mut PaneController {
        match self.active_pane {
            PaneSide::Left => &mut self.left_pane,
            PaneSide::Right => &mut self.right_pane,
        }
    }

    pub fn opposite_pane_ref(&self) -> &PaneController {
        match self.active_pane {
            PaneSide::Left => &self.right_pane,
            PaneSide::Right => &self.left_pane,
        }
    }

    pub fn opposite_pane_mut(&mut self) -> &mut PaneController {
        match self.active_pane {
            PaneSide::Left => &mut self.right_pane,
            PaneSide::Right => &mut self.left_pane,
        }
    }

    pub fn switch_active_pane(&mut self) {
        self.active_pane = self.active_pane.toggle();
    }

    pub fn toggle_dual_pane(&mut self) {
        self.is_dual_pane = !self.is_dual_pane;
    }

    pub fn copy_selection_to_opposite(&mut self, is_move: bool) -> Result<(), String> {
        let items_to_transfer = self.active_pane_ref().get_active_selection_or_cursor();
        if items_to_transfer.is_empty() {
            return Err("No items selected for transfer".to_string());
        }

        let src_is_local = self.active_pane_ref().current_target().is_local;
        let dest_is_local = self.opposite_pane_ref().current_target().is_local;
        let dest_dir = PathBuf::from(&self.opposite_pane_ref().current_path);

        if src_is_local && dest_is_local {
            let total_count = items_to_transfer.len();
            let total_bytes: u64 = items_to_transfer.iter().map(|it| it.size).sum();

            self.transfer_progress = Some(FileTransferProgress {
                title: if is_move {
                    "Moving files...".to_string()
                } else {
                    "Copying files...".to_string()
                },
                current_file: String::new(),
                completed_items: 0,
                total_items: total_count,
                progress: 0.0,
                current_bytes: 0,
                total_bytes,
            });

            for (idx, item) in items_to_transfer.iter().enumerate() {
                if let Some(prog) = &mut self.transfer_progress {
                    prog.current_file = item.name.clone();
                    prog.completed_items = idx;
                    prog.progress = if total_count > 0 {
                        idx as f32 / total_count as f32
                    } else {
                        1.0
                    };
                }

                let src = PathBuf::from(&item.path);
                if is_move {
                    FileExplorerService::move_local(&src, &dest_dir)
                        .map_err(|e| format!("Move error: {}", e))?;
                } else {
                    FileExplorerService::copy_local(&src, &dest_dir, None)
                        .map_err(|e| format!("Copy error: {}", e))?;
                }
            }

            if let Some(prog) = &mut self.transfer_progress {
                prog.completed_items = total_count;
                prog.progress = 1.0;
                prog.current_bytes = total_bytes;
            }

            self.opposite_pane_mut().refresh_items();
            if is_move {
                self.active_pane_mut().clear_selection();
                self.active_pane_mut().refresh_items();
            }
            self.status_message = Some(format!(
                "Successfully {} {} items",
                if is_move { "moved" } else { "copied" },
                total_count
            ));
            Ok(())
        } else {
            Err("Cross-target transfers via remote SFTP/Jump Host configured".to_string())
        }
    }

    pub fn open_editor_for_cursor(&mut self, is_view_only: bool) -> Result<(), String> {
        let item = self
            .active_pane_ref()
            .cursor_item()
            .ok_or_else(|| "No item selected".to_string())?;

        if item.is_parent_dir() {
            self.active_pane_mut().navigate_up();
            return Ok(());
        }

        if item.is_dir {
            self.active_pane_mut().navigate_to(&item.path);
            return Ok(());
        }

        let target = self.active_pane_ref().current_target();
        if target.is_local {
            let content = FileExplorerService::read_local_text(Path::new(&item.path))
                .map_err(|e| format!("Read error: {}", e))?;
            self.editor_modal = Some(TextEditorModalState {
                path: item.path,
                target,
                original_content: content.clone(),
                current_content: content,
                is_dirty: false,
                is_view_only,
            });
            Ok(())
        } else {
            Err("Remote file viewing requires active connection".to_string())
        }
    }

    pub fn save_editor(&mut self) -> Result<(), String> {
        let (path, is_view_only, is_local, content) = {
            let modal = self
                .editor_modal
                .as_ref()
                .ok_or_else(|| "No active editor".to_string())?;
            (
                modal.path.clone(),
                modal.is_view_only,
                modal.target.is_local,
                modal.current_content.clone(),
            )
        };

        if is_view_only {
            return Err("Editor is in read-only mode".to_string());
        }

        if is_local {
            FileExplorerService::write_local_text(Path::new(&path), &content)
                .map_err(|e| format!("Save error: {}", e))?;
            if let Some(modal) = &mut self.editor_modal {
                modal.original_content = content;
                modal.is_dirty = false;
            }
            self.active_pane_mut().refresh_items();
            self.status_message = Some(format!("Saved {}", path));
            Ok(())
        } else {
            Err("Remote file saving requires active connection".to_string())
        }
    }

    pub fn close_editor(&mut self) {
        self.editor_modal = None;
    }

    pub fn create_archive_selected(&mut self, format: &str) -> Result<PathBuf, String> {
        let items = self.active_pane_ref().get_active_selection_or_cursor();
        if items.is_empty() {
            return Err("No items selected for archive".to_string());
        }

        let target = self.active_pane_ref().current_target();
        if !target.is_local {
            return Err("Archiving currently supported for local targets".to_string());
        }

        let current_dir = PathBuf::from(&self.active_pane_ref().current_path);
        let paths: Vec<PathBuf> = items.iter().map(|it| PathBuf::from(&it.path)).collect();

        let out_archive = match format {
            "zip" => {
                let out = current_dir.join("nexus_archive.zip");
                FileExplorerService::create_zip(&paths, &out)
                    .map_err(|e| format!("Zip error: {}", e))?;
                out
            }
            "tar.gz" | "tgz" => {
                let out = current_dir.join("nexus_archive.tar.gz");
                FileExplorerService::create_tar_gz(&paths, &out)
                    .map_err(|e| format!("Tar.gz error: {}", e))?;
                out
            }
            _ => return Err(format!("Unsupported archive format: {}", format)),
        };

        self.active_pane_mut().refresh_items();
        self.status_message = Some(format!("Created archive {:?}", out_archive.file_name()));
        Ok(out_archive)
    }

    pub fn extract_archive_at_cursor(&mut self) -> Result<PathBuf, String> {
        let item = self
            .active_pane_ref()
            .cursor_item()
            .ok_or_else(|| "No item at cursor".to_string())?;

        let target = self.active_pane_ref().current_target();
        if !target.is_local {
            return Err("Extracting currently supported for local targets".to_string());
        }

        let current_dir = PathBuf::from(&self.active_pane_ref().current_path);
        let archive_path = PathBuf::from(&item.path);
        let name = item.name.to_lowercase();

        let dest_dir = current_dir.join(format!("{}_extracted", item.name));

        if name.ends_with(".zip") {
            FileExplorerService::extract_zip(&archive_path, &dest_dir)
                .map_err(|e| format!("Zip extract error: {}", e))?;
        } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            FileExplorerService::extract_tar_gz(&archive_path, &dest_dir)
                .map_err(|e| format!("Tar extract error: {}", e))?;
        } else {
            return Err("Selected item is not a supported archive (.zip or .tar.gz)".to_string());
        }

        self.active_pane_mut().refresh_items();
        self.status_message = Some(format!("Extracted to {:?}", dest_dir.file_name()));
        Ok(dest_dir)
    }

    pub fn delete_selected_items(&mut self) -> Result<(), String> {
        let items = self.active_pane_ref().get_active_selection_or_cursor();
        if items.is_empty() {
            return Err("No items selected for deletion".to_string());
        }

        let target = self.active_pane_ref().current_target();
        if !target.is_local {
            return Err("Deletion currently supported for local targets".to_string());
        }

        let count = items.len();
        for item in &items {
            FileExplorerService::delete_local(Path::new(&item.path))
                .map_err(|e| format!("Delete error: {}", e))?;
        }

        self.active_pane_mut().clear_selection();
        self.active_pane_mut().refresh_items();
        self.status_message = Some(format!("Deleted {} items", count));
        Ok(())
    }
}

#[cfg(feature = "gui")]
pub mod gpui_view {
    use super::*;
    use crate::models::file_explorer_models::SmartIconKind;
    use crate::theme::app_theme::AppPalette;
    use crate::ui::widgets::fuzzy_searchable_dropdown::gpui_widget::render_fuzzy_dropdown_display;
    use gpui::prelude::*;
    use gpui::{div, px, rgb, FontWeight, SharedString};

    pub fn render_file_explorer_view(
        state: &FileExplorerViewState,
        palette: AppPalette,
    ) -> gpui::Div {
        let top_toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.0))
            .py(px(6.0))
            .bg(rgb(palette.surface_secondary))
            .border_b_1()
            .border_color(rgb(palette.input_border_color))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(3.0))
                            .bg(rgb(if state.is_dual_pane {
                                palette.primary_color
                            } else {
                                palette.surface_color
                            }))
                            .text_size(px(11.0))
                            .text_color(rgb(if state.is_dual_pane {
                                0x1E1E1E
                            } else {
                                palette.text_primary
                            }))
                            .child(if state.is_dual_pane {
                                "☷ Dual Pane [Ctrl+d]"
                            } else {
                                "◻ Single Pane [Ctrl+d]"
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(format!(
                                "Active: {:?}",
                                state.active_pane
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(rgb(palette.surface_color))
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_color))
                            .child("[Tab] Switch | [c] Copy | [m] Move | [d] Del | [o] Edit | [F1] Help"),
                    ),
            );

        let mut panes_container = div().flex_1().flex().size_full();

        if state.is_dual_pane {
            let left_active = state.active_pane == PaneSide::Left;
            let right_active = state.active_pane == PaneSide::Right;

            panes_container = panes_container
                .child(
                    div()
                        .flex_1()
                        .child(render_pane(&state.left_pane, left_active, palette)),
                )
                .child(
                    div()
                        .w(px(2.0))
                        .bg(rgb(palette.input_border_color)),
                )
                .child(
                    div()
                        .flex_1()
                        .child(render_pane(&state.right_pane, right_active, palette)),
                );
        } else {
            panes_container = panes_container.child(
                div()
                    .flex_1()
                    .child(render_pane(state.active_pane_ref(), true, palette)),
            );
        }

        let mut root = div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(palette.background))
            .child(top_toolbar)
            .child(panes_container);

        // Editor modal overlay
        if let Some(editor) = &state.editor_modal {
            root = root.child(render_editor_modal(editor, palette));
        }

        // Help dialog overlay
        if state.show_help_dialog {
            root = root.child(render_help_dialog(palette));
        }

        // Transfer progress dialog overlay
        if let Some(prog) = &state.transfer_progress {
            root = root.child(render_transfer_dialog(prog, palette));
        }

        root
    }

    fn render_pane(pane: &PaneController, is_active: bool, palette: AppPalette) -> gpui::Div {
        let border_color = if is_active {
            palette.primary_color
        } else {
            palette.input_border_color
        };

        let target_bar = div()
            .p(px(8.0))
            .bg(rgb(palette.surface_color))
            .border_b_1()
            .border_color(rgb(palette.input_border_color))
            .child(render_fuzzy_dropdown_display(
                &pane.target_dropdown,
                palette,
            ));

        let address_bar = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(8.0))
            .py(px(4.0))
            .bg(rgb(palette.surface_secondary))
            .border_b_1()
            .border_color(rgb(palette.input_border_color))
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(3.0))
                    .bg(rgb(palette.surface_color))
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_primary))
                    .child("↑ .."),
            )
            .child(
                div()
                    .flex_1()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(3.0))
                    .bg(rgb(palette.surface_color))
                    .border_1()
                    .border_color(rgb(palette.input_border_color))
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_primary))
                    .child(SharedString::from(pane.current_path.clone())),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(3.0))
                    .bg(rgb(palette.surface_color))
                    .text_size(px(11.0))
                    .text_color(rgb(palette.primary_color))
                    .child("↻"),
            );

        // Column headers row
        let col_headers = div()
            .flex()
            .items_center()
            .px(px(8.0))
            .py(px(4.0))
            .bg(rgb(palette.surface_secondary))
            .border_b_1()
            .border_color(rgb(palette.input_border_color))
            .text_size(px(11.0))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(palette.text_muted))
            .child(
                div()
                    .w(px(24.0))
                    .child(""),
            )
            .child(
                div()
                    .flex_1()
                    .child(format!(
                        "Name {}",
                        header_sort_indicator(&pane.column_filters, TableColumnKey::Name)
                    )),
            )
            .child(
                div()
                    .w(px(70.0))
                    .child(format!(
                        "Size {}",
                        header_sort_indicator(&pane.column_filters, TableColumnKey::Size)
                    )),
            )
            .child(
                div()
                    .w(px(100.0))
                    .child(format!(
                        "Modified {}",
                        header_sort_indicator(&pane.column_filters, TableColumnKey::Modified)
                    )),
            );

        // Items list
        let mut items_list = div().flex_1().flex().flex_col().overflow_hidden();

        let filtered = pane.filtered_items();
        for (idx, item) in filtered.iter().enumerate() {
            let is_cursor = idx == pane.cursor_index;
            let is_selected = pane.selected_paths.contains(&item.path);
            let smart_icon = SmartIconKind::from_filename(&item.name, item.is_dir);

            let bg_color = if is_selected {
                palette.primary_color & 0x33FFFFFF | 0x22000000
            } else if is_cursor && is_active {
                palette.surface_secondary
            } else {
                palette.background
            };

            let row = div()
                .flex()
                .items_center()
                .px(px(8.0))
                .py(px(3.0))
                .bg(rgb(bg_color))
                .border_b_1()
                .border_color(rgb(palette.input_border_color & 0x22FFFFFF))
                .text_size(px(11.5))
                .child(
                    div()
                        .w(px(24.0))
                        .text_color(rgb(smart_icon.color_rgb(is_selected)))
                        .child(smart_icon.icon_glyph()),
                )
                .child(
                    div()
                        .flex_1()
                        .text_color(rgb(if is_selected {
                            palette.primary_color
                        } else if item.is_dir {
                            0x61AFEF
                        } else {
                            palette.text_primary
                        }))
                        .child(SharedString::from(item.name.clone())),
                )
                .child(
                    div()
                        .w(px(70.0))
                        .text_color(rgb(palette.text_muted))
                        .child(if item.is_dir {
                            "-".to_string()
                        } else {
                            FileExplorerItem::format_size(item.size)
                        }),
                )
                .child(
                    div()
                        .w(px(100.0))
                        .text_color(rgb(palette.text_muted))
                        .child(SharedString::from(item.modified.clone())),
                );

            items_list = items_list.child(row);
        }

        // Footer status bar
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.0))
            .py(px(4.0))
            .bg(rgb(palette.surface_secondary))
            .border_t_1()
            .border_color(rgb(palette.input_border_color))
            .text_size(px(10.5))
            .text_color(rgb(palette.text_muted))
            .child(format!("{} items", filtered.len()))
            .child(format!("{} selected", pane.selected_paths.len()));

        div()
            .flex()
            .flex_col()
            .size_full()
            .border_2()
            .border_color(rgb(border_color))
            .child(target_bar)
            .child(address_bar)
            .child(col_headers)
            .child(items_list)
            .child(footer)
    }

    fn header_sort_indicator(
        filters: &HashMap<TableColumnKey, TableColumnFilter>,
        col: TableColumnKey,
    ) -> &'static str {
        if let Some(f) = filters.get(&col) {
            if f.is_sorted {
                if f.sort_ascending {
                    "▲"
                } else {
                    "▼"
                }
            } else {
                "⇅"
            }
        } else {
            "⇅"
        }
    }

    fn render_editor_modal(editor: &TextEditorModalState, palette: AppPalette) -> gpui::Div {
        div()
            .absolute()
            .size_full()
            .bg(rgb(0x000000 & 0x88FFFFFF))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(700.0))
                    .h(px(500.0))
                    .bg(rgb(palette.background))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(rgb(palette.primary_color))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(12.0))
                            .py(px(8.0))
                            .bg(rgb(palette.surface_secondary))
                            .border_b_1()
                            .border_color(rgb(palette.input_border_color))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(12.0))
                                    .text_color(rgb(palette.text_primary))
                                    .child(format!(
                                        "{}: {}{}",
                                        if editor.is_view_only { "Viewing" } else { "Editing" },
                                        editor.path,
                                        if editor.is_dirty { " *" } else { "" }
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(3.0))
                                            .bg(rgb(palette.primary_color))
                                            .text_size(px(11.0))
                                            .text_color(rgb(0x1E1E1E))
                                            .child(if editor.is_view_only { "Close" } else { "Save" }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .p(px(12.0))
                            .bg(rgb(palette.surface_color))
                            .overflow_hidden()
                            .text_size(px(11.5))
                            .text_color(rgb(palette.text_primary))
                            .child(SharedString::from(editor.current_content.clone())),
                    ),
            )
    }

    fn render_help_dialog(palette: AppPalette) -> gpui::Div {
        div()
            .absolute()
            .size_full()
            .bg(rgb(0x000000 & 0x88FFFFFF))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(520.0))
                    .p(px(16.0))
                    .bg(rgb(palette.background))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(rgb(palette.primary_color))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(14.0))
                            .text_color(rgb(palette.primary_color))
                            .child("NexusFX File Explorer — Retro Keyboard Shortcuts"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(palette.text_primary))
                            .child("• [Tab] : Toggle between Left & Right pane")
                            .child("• [Ctrl+d] : Toggle Single / Dual Pane view")
                            .child("• [↑ / ↓] or [j / k] : Navigate file cursor")
                            .child("• [Space] : Toggle multi-selection on highlighted item")
                            .child("• [c] : Copy selected files to opposite pane")
                            .child("• [m] : Move selected files to opposite pane")
                            .child("• [d] / [Del] : Delete selected files")
                            .child("• [o] : Open in built-in Text Editor")
                            .child("• [v] : View file in read-only mode")
                            .child("• [z] : Compress selection to .zip archive")
                            .child("• [t] : Compress selection to .tar.gz archive")
                            .child("• [x] : Extract highlighted archive")
                            .child("• [r] / [F5] : Refresh directory listing")
                            .child("• [u] / [Backspace] : Go to parent directory")
                            .child("• [F1] : Toggle this shortcuts help dialog"),
                    ),
            )
    }

    fn render_transfer_dialog(prog: &FileTransferProgress, palette: AppPalette) -> gpui::Div {
        let pct = (prog.progress * 100.0).clamp(0.0, 100.0) as usize;
        div()
            .absolute()
            .size_full()
            .bg(rgb(0x000000 & 0x88FFFFFF))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(460.0))
                    .p(px(16.0))
                    .bg(rgb(palette.background))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(rgb(palette.primary_color))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(13.0))
                            .text_color(rgb(palette.primary_color))
                            .child(SharedString::from(prog.title.clone())),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_primary))
                            .child(format!("File: {}", prog.current_file)),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(8.0))
                            .rounded(px(4.0))
                            .bg(rgb(palette.surface_color))
                            .border_1()
                            .border_color(rgb(palette.input_border_color))
                            .child(
                                div()
                                    .w(px((prog.progress.clamp(0.0, 1.0) * 420.0).max(4.0)))
                                    .h_full()
                                    .bg(rgb(palette.primary_color))
                                    .rounded(px(4.0)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_size(px(10.5))
                            .text_color(rgb(palette.text_muted))
                            .child(format!("{}/{} items ({}%)", prog.completed_items, prog.total_items, pct))
                            .child(format!("{}/{}", FileExplorerItem::format_size(prog.current_bytes), FileExplorerItem::format_size(prog.total_bytes))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::session_store::SessionStore;

    #[test]
    fn pane_controller_initializes_and_manages_cursor() {
        let store = SessionStore::new_in_memory();
        let targets = FileExplorerViewState::build_available_targets(store.manager());
        let mut pane = PaneController::new(PaneSide::Left, targets.clone(), targets[0].clone());

        assert_eq!(pane.side, PaneSide::Left);
        assert!(pane.cursor_index == 0);
        pane.move_cursor(1);
        let items = pane.filtered_items();
        if items.len() > 1 {
            assert_eq!(pane.cursor_index, 1);
        }
    }

    #[test]
    fn column_sorting_and_filtering_toggles() {
        let store = SessionStore::new_in_memory();
        let targets = FileExplorerViewState::build_available_targets(store.manager());
        let mut pane = PaneController::new(PaneSide::Left, targets.clone(), targets[0].clone());

        // Test sorting toggling
        pane.toggle_sort(TableColumnKey::Name);
        assert!(pane.column_filters.get(&TableColumnKey::Name).unwrap().is_sorted);
        assert!(pane.column_filters.get(&TableColumnKey::Name).unwrap().sort_ascending);

        pane.toggle_sort(TableColumnKey::Name);
        assert!(!pane.column_filters.get(&TableColumnKey::Name).unwrap().sort_ascending);

        pane.toggle_sort(TableColumnKey::Name);
        assert!(!pane.column_filters.get(&TableColumnKey::Name).unwrap().is_sorted);

        // Test checklist filter
        let mut set = HashSet::new();
        set.insert("non_existent_file.xyz".to_string());
        pane.set_checklist_filter(TableColumnKey::Name, set);
        let filtered = pane.filtered_items();
        // Only parent dir if present, or empty
        assert!(filtered.is_empty() || (filtered.len() == 1 && filtered[0].is_parent_dir()));
    }

    #[test]
    fn selection_management_and_range_selection() {
        let store = SessionStore::new_in_memory();
        let targets = FileExplorerViewState::build_available_targets(store.manager());
        let mut pane = PaneController::new(PaneSide::Left, targets.clone(), targets[0].clone());

        pane.select_all();
        let count = pane.selected_paths.len();
        pane.clear_selection();
        assert_eq!(pane.selected_paths.len(), 0);

        if count > 1 {
            pane.select_range_to(1);
            assert!(!pane.selected_paths.is_empty());
        }
    }

    #[test]
    fn active_pane_and_dual_pane_toggles() {
        let store = SessionStore::new_in_memory();
        let mut view = FileExplorerViewState::new(store.manager());

        assert_eq!(view.active_pane, PaneSide::Left);
        assert!(view.is_dual_pane);

        view.switch_active_pane();
        assert_eq!(view.active_pane, PaneSide::Right);

        view.toggle_dual_pane();
        assert!(!view.is_dual_pane);
    }

    #[test]
    fn cross_pane_copy_and_editor_lifecycle() {
        let temp_dir = std::env::temp_dir().join(format!("nexus_test_explorer_{}", uuid::Uuid::new_v4()));
        let left_dir = temp_dir.join("left");
        let right_dir = temp_dir.join("right");
        std::fs::create_dir_all(&left_dir).unwrap();
        std::fs::create_dir_all(&right_dir).unwrap();

        let test_file = left_dir.join("sample.txt");
        std::fs::write(&test_file, "initial content").unwrap();

        let store = SessionStore::new_in_memory();
        let mut view = FileExplorerViewState::new(store.manager());
        view.left_pane.current_path = left_dir.to_string_lossy().to_string();
        view.left_pane.refresh_items();
        view.right_pane.current_path = right_dir.to_string_lossy().to_string();
        view.right_pane.refresh_items();

        // Find sample.txt and move cursor to it
        let items = view.left_pane.filtered_items();
        let sample_idx = items.iter().position(|it| it.name == "sample.txt").unwrap();
        view.left_pane.cursor_index = sample_idx;

        // Open in editor
        view.open_editor_for_cursor(false).unwrap();
        assert!(view.editor_modal.is_some());
        let modal = view.editor_modal.as_mut().unwrap();
        assert_eq!(modal.current_content, "initial content");
        modal.current_content = "edited content".to_string();
        modal.is_dirty = true;

        view.save_editor().unwrap();
        assert_eq!(std::fs::read_to_string(&test_file).unwrap(), "edited content");
        view.close_editor();
        assert!(view.editor_modal.is_none());

        // Copy sample.txt from left to right pane
        view.copy_selection_to_opposite(false).unwrap();
        assert!(view.transfer_progress.is_some());
        let dest_file = right_dir.join("sample.txt");
        assert!(dest_file.exists());
        assert_eq!(std::fs::read_to_string(&dest_file).unwrap(), "edited content");

        // Clean up
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
