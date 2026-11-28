use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use uuid::Uuid;

use crate::models::playbook_models::{PlaybookBlock, PlaybookBlockType, PlaybookDocument};
use crate::services::playbook_parser::{PlaybookParseError, PlaybookParser};
use crate::ui::widgets::fuzzy_searchable_dropdown::FuzzyDropdownState;

pub const SUPPORTED_RUNBOOK_EXTENSIONS: &[&str] = &[
    "nxnb", "md", "markdown", "docx", "sh", "bash", "txt", "conf",
];

pub const SYNCED_TARGET_LABEL: &str = "Synced with Command Pane";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTreeNode {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_directory: bool,
    pub is_expanded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatchLocation {
    pub block_index: usize,
    pub match_index_in_block: usize,
}

#[derive(Debug, Clone)]
pub struct DeletedBlockHistory {
    pub tab_file_path: PathBuf,
    pub index: usize,
    pub block: PlaybookBlock,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloatingSendProgressState {
    pub target_node: String,
    pub current_line_index: usize,
    pub total_lines: usize,
    pub current_command: String,
    pub is_completed: bool,
    pub error_message: Option<String>,
    pub auto_close: bool,
}

pub struct OpenRunbookTab {
    pub file_path: PathBuf,
    pub file_name: String,
    pub document: Option<PlaybookDocument>,
    pub error_message: Option<String>,
    pub show_saved_feedback: bool,
    pub cell_target_dropdowns: HashMap<String, FuzzyDropdownState<String>>,
}

impl OpenRunbookTab {
    pub fn rebuild_cell_dropdowns(&mut self, available_targets: &[String]) {
        let mut options = vec![SYNCED_TARGET_LABEL.to_string()];
        for t in available_targets {
            if !options.contains(t) {
                options.push(t.clone());
            }
        }

        let Some(doc) = &self.document else {
            return;
        };

        for block in &doc.blocks {
            if block.block_type != PlaybookBlockType::ScriptCell {
                continue;
            }
            let selected = block
                .target_node_override
                .clone()
                .unwrap_or_else(|| SYNCED_TARGET_LABEL.to_string());
            let mut block_opts = options.clone();
            if !block_opts.contains(&selected) {
                block_opts.insert(0, selected.clone());
            }

            self.cell_target_dropdowns.insert(
                block.id.clone(),
                FuzzyDropdownState::new(
                    format!("cell_target_{}", block.id),
                    block_opts,
                    Some(selected),
                    |s| s.clone(),
                    "Select Target Node...",
                ),
            );
        }
    }
}

pub struct InteractiveRunbookSidebarState {
    pub is_visible: bool,
    pub resolved_dir_path: PathBuf,
    pub expanded_folders: HashSet<String>,
    pub selected_folder_path: Option<PathBuf>,
    pub selected_file_path: Option<PathBuf>,
    pub tree_nodes: Vec<FileTreeNode>,
    pub open_tabs: Vec<OpenRunbookTab>,
    /// `0` = permanent `Files` tab; `1..=open_tabs.len()` = opened document tab at `active_tab_index - 1`.
    pub active_tab_index: usize,
    pub selected_block_id: Option<String>,
    pub is_find_bar_open: bool,
    pub search_query: String,
    pub search_matches: Vec<SearchMatchLocation>,
    pub current_match_index: usize,
    pub deleted_block_history: Vec<DeletedBlockHistory>,
    pub active_send_progress: Option<FloatingSendProgressState>,
}

impl Default for InteractiveRunbookSidebarState {
    fn default() -> Self {
        Self::new("general")
    }
}

impl InteractiveRunbookSidebarState {
    pub fn new(default_dir: impl Into<PathBuf>) -> Self {
        let resolved = resolve_directory_path(default_dir.into());
        let mut state = Self {
            is_visible: false,
            selected_folder_path: Some(resolved.clone()),
            resolved_dir_path: resolved,
            expanded_folders: HashSet::new(),
            selected_file_path: None,
            tree_nodes: Vec::new(),
            open_tabs: Vec::new(),
            active_tab_index: 0,
            selected_block_id: None,
            is_find_bar_open: false,
            search_query: String::new(),
            search_matches: Vec::new(),
            current_match_index: 0,
            deleted_block_history: Vec::new(),
            active_send_progress: None,
        };
        state.refresh_files();
        state
    }

    pub fn refresh_files(&mut self) {
        self.tree_nodes.clear();
        if !self.resolved_dir_path.exists() {
            return;
        }
        let expanded = self.expanded_folders.clone();
        scan_directory_recursive(&self.resolved_dir_path, 0, &expanded, &mut self.tree_nodes);
    }

    pub fn toggle_folder(&mut self, folder_path: &Path) {
        let norm = normalize_path(folder_path);
        if !self.expanded_folders.remove(&norm) {
            self.expanded_folders.insert(norm);
        }
        self.selected_folder_path = Some(folder_path.to_path_buf());
        self.selected_file_path = None;
        self.refresh_files();
    }

    pub fn collapse_all_folders(&mut self) {
        self.expanded_folders.clear();
        self.selected_folder_path = Some(self.resolved_dir_path.clone());
        self.selected_file_path = None;
        self.refresh_files();
    }

    pub fn target_creation_directory(&self) -> PathBuf {
        if let Some(folder) = &self.selected_folder_path
            && folder.is_dir()
        {
            return folder.clone();
        }
        if let Some(file) = &self.selected_file_path
            && let Some(parent) = file.parent()
            && parent.is_dir()
        {
            return parent.to_path_buf();
        }
        self.resolved_dir_path.clone()
    }

    pub fn create_new_notebook(
        &mut self,
        raw_name: &str,
        available_targets: &[String],
    ) -> std::io::Result<PathBuf> {
        let mut base = raw_name.trim().to_string();
        for ext in SUPPORTED_RUNBOOK_EXTENSIONS {
            let suffix = format!(".{}", ext);
            if base.to_ascii_lowercase().ends_with(&suffix) {
                base.truncate(base.len() - suffix.len());
                break;
            }
        }
        if base.trim().is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Notebook name cannot be empty",
            ));
        }

        let target_dir = self.target_creation_directory();
        fs::create_dir_all(&target_dir)?;
        let file_path = target_dir.join(format!("{}.nxnb", base));
        if !file_path.exists() {
            fs::write(&file_path, format!("# {}\n", base))?;
        }
        self.expanded_folders.insert(normalize_path(&target_dir));
        self.refresh_files();
        self.open_file_in_tab(&file_path, available_targets);
        Ok(file_path)
    }

    pub fn create_new_folder(&mut self, folder_name: &str) -> std::io::Result<PathBuf> {
        let trimmed = folder_name.trim();
        if trimmed.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Folder name cannot be empty",
            ));
        }
        let target_dir = self.target_creation_directory();
        let new_dir = target_dir.join(trimmed);
        fs::create_dir_all(&new_dir)?;
        self.expanded_folders.insert(normalize_path(&target_dir));
        self.refresh_files();
        Ok(new_dir)
    }

    pub fn delete_path(&mut self, path: &Path) -> std::io::Result<()> {
        let norm = normalize_path(path);
        if path.is_dir() {
            fs::remove_dir_all(path)?;
            let prefix = format!("{}/", norm.trim_end_matches('/'));
            self.open_tabs.retain(|t| {
                let tn = normalize_path(&t.file_path);
                tn != norm && !tn.starts_with(&prefix)
            });
            self.expanded_folders.remove(&norm);
        } else if path.is_file() {
            fs::remove_file(path)?;
            self.open_tabs
                .retain(|t| normalize_path(&t.file_path) != norm);
        }

        if self.open_tabs.is_empty() {
            self.active_tab_index = 0;
        } else if self.active_tab_index > self.open_tabs.len() {
            self.active_tab_index = self.open_tabs.len();
        }
        self.refresh_files();
        Ok(())
    }

    pub fn open_file_in_tab(&mut self, path: &Path, available_targets: &[String]) {
        let norm = normalize_path(path);
        if let Some(existing_idx) = self
            .open_tabs
            .iter()
            .position(|t| normalize_path(&t.file_path) == norm)
        {
            self.active_tab_index = existing_idx + 1;
            self.recompute_search_matches();
            return;
        }

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();

        let (document, error_message) = match PlaybookParser::load_from_path(path) {
            Ok(doc) => (Some(doc), None),
            Err(err) => (None, Some(err.to_string())),
        };

        let mut tab = OpenRunbookTab {
            file_path: path.to_path_buf(),
            file_name,
            document,
            error_message,
            show_saved_feedback: false,
            cell_target_dropdowns: HashMap::new(),
        };
        tab.rebuild_cell_dropdowns(available_targets);

        self.open_tabs.push(tab);
        self.active_tab_index = self.open_tabs.len();
        self.recompute_search_matches();
    }

    pub fn close_tab(&mut self, open_tab_index: usize) {
        if open_tab_index >= self.open_tabs.len() {
            return;
        }
        self.open_tabs.remove(open_tab_index);
        if self.open_tabs.is_empty() {
            self.active_tab_index = 0;
        } else if self.active_tab_index > self.open_tabs.len() {
            self.active_tab_index = self.open_tabs.len();
        }
        self.recompute_search_matches();
    }

    pub fn active_open_tab(&self) -> Option<&OpenRunbookTab> {
        if self.active_tab_index == 0 {
            None
        } else {
            self.open_tabs.get(self.active_tab_index - 1)
        }
    }

    pub fn active_open_tab_mut(&mut self) -> Option<&mut OpenRunbookTab> {
        if self.active_tab_index == 0 {
            None
        } else {
            self.open_tabs.get_mut(self.active_tab_index - 1)
        }
    }

    pub fn active_document(&self) -> Option<&PlaybookDocument> {
        self.active_open_tab()?.document.as_ref()
    }

    pub fn active_document_mut(&mut self) -> Option<&mut PlaybookDocument> {
        self.active_open_tab_mut()?.document.as_mut()
    }

    pub fn sync_available_targets(&mut self, available_targets: &[String]) {
        for tab in &mut self.open_tabs {
            tab.rebuild_cell_dropdowns(available_targets);
        }
    }

    pub fn insert_block_above(
        &mut self,
        reference_block_id: &str,
        block_type: PlaybookBlockType,
        available_targets: &[String],
    ) -> Option<String> {
        self.insert_block_relative(reference_block_id, block_type, false, available_targets)
    }

    pub fn insert_block_below(
        &mut self,
        reference_block_id: &str,
        block_type: PlaybookBlockType,
        available_targets: &[String],
    ) -> Option<String> {
        self.insert_block_relative(reference_block_id, block_type, true, available_targets)
    }

    fn insert_block_relative(
        &mut self,
        reference_block_id: &str,
        block_type: PlaybookBlockType,
        after: bool,
        available_targets: &[String],
    ) -> Option<String> {
        let tab = self.active_open_tab_mut()?;
        let doc = tab.document.as_mut()?;
        let pos = doc
            .blocks
            .iter()
            .position(|b| b.id == reference_block_id)?;
        let insert_idx = if after { pos + 1 } else { pos };
        let new_id = format!("block_{}", Uuid::new_v4().simple());
        let new_block = match block_type {
            PlaybookBlockType::Heading => PlaybookBlock::new_heading(new_id.clone(), 2, ""),
            PlaybookBlockType::Text => PlaybookBlock::new_text(new_id.clone(), ""),
            PlaybookBlockType::ScriptCell => PlaybookBlock::new_script_cell(new_id.clone(), ""),
        };
        doc.blocks.insert(insert_idx, new_block);
        doc.is_modified = true;
        tab.rebuild_cell_dropdowns(available_targets);
        self.selected_block_id = Some(new_id.clone());
        self.recompute_search_matches();
        Some(new_id)
    }

    pub fn update_block_content(&mut self, block_id: &str, new_content: impl Into<String>) -> bool {
        let Some(doc) = self.active_document_mut() else {
            return false;
        };
        let Some(block) = doc.blocks.iter_mut().find(|b| b.id == block_id) else {
            return false;
        };
        let content = new_content.into();
        if block.content != content {
            block.content = content;
            block.last_executed_time = None;
            block.last_executed_target = None;
            doc.is_modified = true;
            self.recompute_search_matches();
        }
        true
    }

    pub fn set_block_target_override(&mut self, block_id: &str, target: &str) {
        let Some(tab) = self.active_open_tab_mut() else {
            return;
        };
        if let Some(dropdown) = tab.cell_target_dropdowns.get_mut(block_id) {
            dropdown.selected_item = Some(target.to_string());
            dropdown.is_open = false;
        }
        if let Some(doc) = &mut tab.document
            && let Some(block) = doc.blocks.iter_mut().find(|b| b.id == block_id)
        {
            if target == SYNCED_TARGET_LABEL {
                block.target_node_override = None;
            } else {
                block.target_node_override = Some(target.to_string());
            }
            if block.last_executed_target.as_deref() != Some(target) {
                block.last_executed_time = None;
                block.last_executed_target = None;
            }
        }
    }

    pub fn delete_block(&mut self, block_id: &str) -> bool {
        let Some(tab) = self.active_open_tab_mut() else {
            return false;
        };
        let tab_path = tab.file_path.clone();
        let Some(doc) = &mut tab.document else {
            return false;
        };
        let Some(idx) = doc.blocks.iter().position(|b| b.id == block_id) else {
            return false;
        };
        let removed = doc.blocks.remove(idx);
        doc.is_modified = true;
        tab.cell_target_dropdowns.remove(block_id);
        self.deleted_block_history.push(DeletedBlockHistory {
            tab_file_path: tab_path,
            index: idx,
            block: removed,
        });
        self.recompute_search_matches();
        true
    }

    pub fn undo_delete_block(&mut self, available_targets: &[String]) -> bool {
        let Some(active_path) = self.active_open_tab().map(|t| t.file_path.clone()) else {
            return false;
        };
        let Some(hist_pos) = self
            .deleted_block_history
            .iter()
            .rposition(|h| h.tab_file_path == active_path)
        else {
            return false;
        };
        let entry = self.deleted_block_history.remove(hist_pos);
        let Some(tab) = self.active_open_tab_mut() else {
            return false;
        };
        let Some(doc) = &mut tab.document else {
            return false;
        };
        let insert_idx = entry.index.min(doc.blocks.len());
        let restored_id = entry.block.id.clone();
        doc.blocks.insert(insert_idx, entry.block);
        doc.is_modified = true;
        tab.rebuild_cell_dropdowns(available_targets);
        self.selected_block_id = Some(restored_id);
        self.recompute_search_matches();
        true
    }

    pub fn save_active_document(&mut self) -> Result<(), PlaybookParseError> {
        let Some(tab) = self.active_open_tab_mut() else {
            return Ok(());
        };
        let path = tab.file_path.clone();
        let Some(doc) = &mut tab.document else {
            return Ok(());
        };
        PlaybookParser::save_to_path(doc, &path)?;
        doc.is_modified = false;
        tab.show_saved_feedback = true;
        Ok(())
    }

    pub fn set_search_query(&mut self, query: impl Into<String>) {
        self.search_query = query.into();
        self.recompute_search_matches();
    }

    pub fn recompute_search_matches(&mut self) {
        self.search_matches.clear();
        self.current_match_index = 0;

        let q = self.search_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return;
        }
        let Some(doc) = self.active_document() else {
            return;
        };

        let mut matches = Vec::new();
        for (block_idx, block) in doc.blocks.iter().enumerate() {
            let lower = block.content.to_ascii_lowercase();
            let mut start = 0usize;
            let mut match_in_block = 0usize;
            while let Some(rel) = lower[start..].find(&q) {
                matches.push(SearchMatchLocation {
                    block_index: block_idx,
                    match_index_in_block: match_in_block,
                });
                start += rel + q.len();
                match_in_block += 1;
            }
        }
        self.search_matches = matches;
    }

    pub fn next_search_match(&mut self) {
        if !self.search_matches.is_empty() {
            self.current_match_index = (self.current_match_index + 1) % self.search_matches.len();
        }
    }

    pub fn prev_search_match(&mut self) {
        if !self.search_matches.is_empty() {
            if self.current_match_index == 0 {
                self.current_match_index = self.search_matches.len() - 1;
            } else {
                self.current_match_index -= 1;
            }
        }
    }

    pub fn record_block_execution(&mut self, block_id: &str, target_label: &str, lines: &[String]) {
        if let Some(doc) = self.active_document_mut()
            && let Some(block) = doc.blocks.iter_mut().find(|b| b.id == block_id)
        {
            block.last_executed_time = Some(Utc::now());
            block.last_executed_target = Some(target_label.to_string());
        }

        let last_cmd = lines.last().cloned().unwrap_or_default();
        self.active_send_progress = Some(FloatingSendProgressState {
            target_node: target_label.to_string(),
            current_line_index: lines.len(),
            total_lines: lines.len(),
            current_command: last_cmd,
            is_completed: true,
            error_message: None,
            auto_close: true,
        });
    }

    pub fn dismiss_send_progress(&mut self) {
        self.active_send_progress = None;
    }
}

fn resolve_directory_path(configured: PathBuf) -> PathBuf {
    if configured.is_dir() {
        return configured;
    }
    if configured == Path::new("general") {
        let fallbacks = [
            PathBuf::from("general"),
            PathBuf::from("../general"),
            PathBuf::from(r"c:\Dev\projects\nexus_fx\general"),
        ];
        for cand in fallbacks {
            if cand.is_dir() {
                return cand;
            }
        }
    }
    configured
}

fn normalize_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn is_supported_runbook_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| SUPPORTED_RUNBOOK_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn scan_directory_recursive(
    dir: &Path,
    depth: usize,
    expanded_folders: &HashSet<String>,
    out: &mut Vec<FileTreeNode>,
) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };

    let mut sub_dirs: Vec<PathBuf> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();

    for entry in read_dir.flatten() {
        let p = entry.path();
        if p.is_dir() {
            sub_dirs.push(p);
        } else if p.is_file() && is_supported_runbook_file(&p) {
            files.push(p);
        }
    }

    sub_dirs.sort_by_key(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    });
    files.sort_by_key(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    });

    for sub in sub_dirs {
        let norm = normalize_path(&sub);
        let is_expanded = expanded_folders.contains(&norm);
        let name = sub
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("folder")
            .to_string();
        out.push(FileTreeNode {
            path: sub.clone(),
            name,
            depth,
            is_directory: true,
            is_expanded,
        });
        if is_expanded {
            scan_directory_recursive(&sub, depth + 1, expanded_folders, out);
        }
    }

    for f in files {
        let name = f
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        out.push(FileTreeNode {
            path: f,
            name,
            depth,
            is_directory: false,
            is_expanded: false,
        });
    }
}

#[cfg(feature = "gui")]
pub mod gpui_view {
    use super::*;
    use crate::theme::app_theme::AppPalette;
    use crate::ui::widgets::fuzzy_searchable_dropdown::gpui_widget::render_fuzzy_dropdown_display;
    use gpui::prelude::*;
    use gpui::{div, px, rgb, FontWeight, SharedString};

    pub fn render_interactive_runbook_sidebar(
        state: &InteractiveRunbookSidebarState,
        palette: AppPalette,
    ) -> gpui::Div {
        let mut tab_bar = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(6.0))
            .bg(rgb(palette.surface_secondary))
            .border_b_1()
            .border_color(rgb(palette.input_border_color))
            .child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(3.0))
                    .bg(rgb(if state.active_tab_index == 0 {
                        palette.surface_color
                    } else {
                        palette.background
                    }))
                    .border_1()
                    .border_color(rgb(if state.active_tab_index == 0 {
                        palette.primary_color
                    } else {
                        palette.input_border_color
                    }))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(if state.active_tab_index == 0 {
                        palette.primary_color
                    } else {
                        palette.text_primary
                    }))
                    .child("📁 Files"),
            );

        for (i, tab) in state.open_tabs.iter().enumerate() {
            let is_active = state.active_tab_index == i + 1;
            let dirty_suffix = if tab.document.as_ref().is_some_and(|d| d.is_modified) {
                " *"
            } else {
                ""
            };
            tab_bar = tab_bar.child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(3.0))
                    .bg(rgb(if is_active {
                        palette.surface_color
                    } else {
                        palette.background
                    }))
                    .border_1()
                    .border_color(rgb(if is_active {
                        palette.primary_color
                    } else {
                        palette.input_border_color
                    }))
                    .text_size(px(11.0))
                    .text_color(rgb(if is_active {
                        palette.primary_color
                    } else {
                        palette.text_primary
                    }))
                    .child(SharedString::from(format!(
                        "📓 {}{}",
                        tab.file_name, dirty_suffix
                    ))),
            );
        }

        let body = if state.active_tab_index == 0 {
            render_files_tree_tab(state, palette)
        } else if let Some(active_tab) = state.active_open_tab() {
            render_open_notebook_tab(state, active_tab, palette)
        } else {
            div().flex_1()
        };

        div()
            .w(px(400.0))
            .h_full()
            .flex()
            .flex_col()
            .rounded(px(4.0))
            .bg(rgb(palette.surface_color))
            .border_1()
            .border_color(rgb(palette.input_border_color))
            .child(tab_bar)
            .child(body)
    }

    fn render_files_tree_tab(
        state: &InteractiveRunbookSidebarState,
        palette: AppPalette,
    ) -> gpui::Div {
        let toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.0))
            .py(px(6.0))
            .bg(rgb(palette.surface_secondary))
            .border_b_1()
            .border_color(rgb(palette.input_border_color))
            .text_size(px(11.0))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.text_color))
                    .child("Runbooks & Playbooks"),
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
                            .text_color(rgb(palette.primary_color))
                            .child("+ .nxnb"),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(rgb(palette.surface_color))
                            .text_color(rgb(palette.accent_color))
                            .child("+ Folder"),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(rgb(palette.surface_color))
                            .text_color(rgb(palette.text_color))
                            .child("↻"),
                    ),
            );

        let mut list = div().flex_1().p(px(8.0)).flex().flex_col().gap(px(3.0));
        if state.tree_nodes.is_empty() {
            list = list.child(
                div()
                    .p(px(12.0))
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_muted))
                    .child(SharedString::from(format!(
                        "No notebooks found in '{}'. Click '+ .nxnb' to create one.",
                        state.resolved_dir_path.display()
                    ))),
            );
        } else {
            for node in &state.tree_nodes {
                let indent = (node.depth as f32) * 14.0;
                let icon = if node.is_directory {
                    if node.is_expanded {
                        "📂"
                    } else {
                        "📁"
                    }
                } else {
                    "📄"
                };
                list = list.child(
                    div()
                        .pl(px(8.0 + indent))
                        .pr(px(8.0))
                        .py(px(4.0))
                        .rounded(px(3.0))
                        .text_size(px(12.0))
                        .text_color(rgb(if node.is_directory {
                            palette.accent_color
                        } else {
                            palette.text_primary
                        }))
                        .child(SharedString::from(format!("{} {}", icon, node.name))),
                );
            }
        }

        div().flex_1().flex().flex_col().child(toolbar).child(list)
    }

    fn render_open_notebook_tab(
        state: &InteractiveRunbookSidebarState,
        tab: &OpenRunbookTab,
        palette: AppPalette,
    ) -> gpui::Div {
        let Some(doc) = &tab.document else {
            let err = tab
                .error_message
                .clone()
                .unwrap_or_else(|| "Unable to load document".to_string());
            return div()
                .flex_1()
                .p(px(16.0))
                .text_size(px(12.0))
                .text_color(rgb(palette.error_color))
                .child(SharedString::from(err));
        };

        let doc_toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(10.0))
            .py(px(6.0))
            .bg(rgb(palette.surface_secondary))
            .border_b_1()
            .border_color(rgb(palette.input_border_color))
            .text_size(px(11.0))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.primary_color))
                    .child(SharedString::from(doc.title.clone())),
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
                            .text_color(rgb(palette.text_color))
                            .child(SharedString::from(format!(
                                "Find ({})",
                                state.search_matches.len()
                            ))),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(rgb(palette.primary_color))
                            .text_color(rgb(0xFFFFFF))
                            .child("Save 💾"),
                    ),
            );

        let mut blocks_col = div().flex_1().p(px(10.0)).flex().flex_col().gap(px(8.0));

        for block in &doc.blocks {
            match block.block_type {
                PlaybookBlockType::Heading => {
                    let size = match block.heading_level {
                        1 => 15.0,
                        2 => 14.0,
                        _ => 13.0,
                    };
                    blocks_col = blocks_col.child(
                        div()
                            .text_size(px(size))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(palette.primary_color))
                            .child(SharedString::from(block.content.clone())),
                    );
                }
                PlaybookBlockType::Text => {
                    blocks_col = blocks_col.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_primary))
                            .child(SharedString::from(block.content.clone())),
                    );
                }
                PlaybookBlockType::ScriptCell => {
                    let lines = block.lines();
                    let line_count = lines.len().max(1);
                    let mut gutter = div()
                        .px(px(8.0))
                        .py(px(6.0))
                        .bg(rgb(palette.surface_secondary))
                        .border_r_1()
                        .border_color(rgb(palette.input_border_color))
                        .flex()
                        .flex_col();
                    for idx in 1..=line_count {
                        gutter = gutter.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(palette.text_muted))
                                .child(SharedString::from(idx.to_string())),
                        );
                    }

                    let code_body = div()
                        .flex_1()
                        .p(px(6.0))
                        .bg(rgb(palette.background))
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text_primary))
                        .child(SharedString::from(block.content.clone()));

                    let mut cell_header = div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(8.0))
                        .py(px(4.0))
                        .bg(rgb(palette.surface_secondary))
                        .border_b_1()
                        .border_color(rgb(palette.input_border_color))
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .bg(rgb(palette.success_color))
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x1E1E2E))
                                .child(SharedString::from(format!("▷ Run ({} lines)", lines.len()))),
                        );

                    if let Some(dropdown) = tab.cell_target_dropdowns.get(&block.id) {
                        cell_header = cell_header.child(
                            div()
                                .w(px(200.0))
                                .child(render_fuzzy_dropdown_display(dropdown, palette)),
                        );
                    }

                    blocks_col = blocks_col.child(
                        div()
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(rgb(palette.input_border_color))
                            .flex()
                            .flex_col()
                            .child(cell_header)
                            .child(div().flex().child(gutter).child(code_body)),
                    );
                }
            }
        }

        div()
            .flex_1()
            .flex()
            .flex_col()
            .child(doc_toolbar)
            .child(blocks_col)
    }

    pub fn render_floating_send_progress_dialog(
        progress: &FloatingSendProgressState,
        palette: AppPalette,
    ) -> gpui::Div {
        let status_text = if let Some(err) = &progress.error_message {
            format!("Error: {}", err)
        } else if progress.is_completed {
            format!(
                "✓ Execution Completed ({}/{} lines)",
                progress.current_line_index, progress.total_lines
            )
        } else {
            format!(
                "Sending line {}/{}: {}",
                progress.current_line_index, progress.total_lines, progress.current_command
            )
        };

        div()
            .w(px(420.0))
            .p(px(16.0))
            .rounded(px(6.0))
            .bg(rgb(palette.surface_color))
            .border_1()
            .border_color(rgb(if progress.is_completed {
                palette.success_color
            } else {
                palette.primary_color
            }))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.primary_color))
                    .child(SharedString::from(format!(
                        "⚡ Target: {}",
                        progress.target_node
                    ))),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(if progress.is_completed {
                        palette.success_color
                    } else {
                        palette.text_primary
                    }))
                    .child(SharedString::from(status_text)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runbook_sidebar_creates_nxnb_manages_blocks_undo_and_find_matches() {
        let temp_dir = std::env::temp_dir().join(format!(
            "nexus_fx_runbook_test_{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&temp_dir).unwrap();

        let mut sidebar = InteractiveRunbookSidebarState::new(&temp_dir);
        let targets = vec![
            "All Connected Sessions".to_string(),
            "Tab: CORE_1".to_string(),
        ];

        let created = sidebar
            .create_new_notebook("daily_check", &targets)
            .unwrap();
        assert!(created.ends_with("daily_check.nxnb"));
        assert_eq!(sidebar.open_tabs.len(), 1);
        assert_eq!(sidebar.active_tab_index, 1);

        let first_block_id = sidebar.active_document().unwrap().blocks[0].id.clone();
        let script_id = sidebar
            .insert_block_below(&first_block_id, PlaybookBlockType::ScriptCell, &targets)
            .unwrap();
        sidebar.update_block_content(&script_id, "uptime\ndf -h\nfree -m");

        // Verify mandatory FuzzyDropdownState<String> was created for the script cell
        let tab = sidebar.active_open_tab().unwrap();
        assert!(tab.cell_target_dropdowns.contains_key(&script_id));

        // Find in document
        sidebar.set_search_query("df");
        assert_eq!(sidebar.search_matches.len(), 1);
        assert_eq!(sidebar.search_matches[0].block_index, 1);

        // Delete block & undo
        assert!(sidebar.delete_block(&script_id));
        assert_eq!(sidebar.active_document().unwrap().blocks.len(), 1);
        assert!(sidebar.undo_delete_block(&targets));
        assert_eq!(sidebar.active_document().unwrap().blocks.len(), 2);

        // Save modified document to disk
        sidebar.save_active_document().unwrap();
        assert!(!sidebar.active_document().unwrap().is_modified);

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
