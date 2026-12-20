//! The sidebar's part of running a script cell: what is sent and where. The
//! page does the sending (`nexus/runbook_run.rs`).

use std::time::{Duration, Instant};

use chrono::Utc;
use gpui::{Context, Window};
use nexus_core::runbook::models::{PlaybookBlock, PlaybookBlockType, PlaybookDocument};
use nexus_core::runbook::run::{SYNCED_TARGET, lines_to_send, resolve_target};

use crate::runbook::sidebar::{RunbookEvent, RunbookSidebar};

/// Longer than the pause before a held key repeats.
const ENTER_REPEAT: Duration = Duration::from_millis(1100);

/// A script cell asked to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRequest {
    pub file: String,
    pub block: String,
    pub target: String,
    pub lines: Vec<String>,
    /// All the cell's lines, not a selection: it counts as the cell's last run.
    pub whole: bool,
}

/// A target asked to be chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickRequest {
    pub file: String,
    /// The cell, or `None` for the notebook.
    pub cell: Option<String>,
    pub current: String,
    pub notebook: String,
    pub follows_notebook: bool,
}

impl RunbookSidebar {
    fn run_doc(&self) -> Option<&PlaybookDocument> {
        self.tabs.get(self.active.wrapping_sub(1))?.doc.as_ref()
    }

    pub(crate) fn notebook_target(&self, doc: &PlaybookDocument) -> String {
        resolve_target(None, self.notebook_targets.get(&doc.file_path).map(String::as_str))
    }

    pub(crate) fn cell_target(&self, doc: &PlaybookDocument, block: &PlaybookBlock) -> String {
        resolve_target(block.target_node_override.as_deref(), self.notebook_targets.get(&doc.file_path).map(String::as_str))
    }

    /// A target as a chip says it: `Broadcast (a, b)` for the Command Pane's.
    pub(crate) fn shown_target(&self, target: String) -> String {
        if target != SYNCED_TARGET {
            return target;
        }
        if self.synced_names.is_empty() {
            return "Broadcast".to_string();
        }
        format!("Broadcast ({})", self.synced_names.join(", "))
    }

    /// `_selectActiveOrFirstScriptCell`: the selected cell, else the next one
    /// below the selection, else the first.
    fn active_script_cell(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let doc = self.run_doc()?;
        let selected = self.sel_block.as_ref().or(self.last_block.as_ref()).and_then(|id| doc.blocks.iter().position(|b| b.id == *id));
        let script = |b: &PlaybookBlock| b.block_type == PlaybookBlockType::ScriptCell;
        let index = selected
            .and_then(|from| doc.blocks.iter().skip(from).position(script).map(|i| i + from))
            .or_else(|| doc.blocks.iter().position(script))?;
        let id = doc.blocks[index].id.clone();
        if self.sel_block.as_deref() != Some(id.as_str()) {
            self.select_block(index, cx);
        }
        Some(id)
    }

    /// The send button of a cell. While it is being sent the button stops it.
    pub(crate) fn run_cell(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.run_doc() else { return };
        let file = doc.file_path.clone();
        let Some(block) = doc.blocks.iter().find(|b| b.id == id) else { return };
        if self.is_sending(&file, id) {
            cx.emit(RunbookEvent::Stop);
            return;
        }
        let selection = self.editor_selection(id, cx);
        let lines = lines_to_send(&block.lines_to_execute(selection));
        if lines.is_empty() {
            return;
        }
        let whole = lines == lines_to_send(&block.lines());
        let target = self.cell_target(doc, block);
        cx.emit(RunbookEvent::Run(RunRequest { file, block: id.to_string(), target, lines, whole }));
    }

    /// Whether this Ctrl or Shift Enter is a new press. A key held down repeats
    /// (the field's action does not say so), each repeat soon after the last.
    pub(crate) fn take_enter(&mut self) -> bool {
        let fresh = self.last_enter.is_none_or(|at| at.elapsed() > ENTER_REPEAT);
        self.last_enter = Some(Instant::now());
        fresh
    }

    /// Ctrl or Shift with Enter.
    pub(crate) fn run_active(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.active_script_cell(cx) {
            // A second press while it is being sent does not stop it.
            let file = self.run_doc().map(|d| d.file_path.clone()).unwrap_or_default();
            if !self.is_sending(&file, &id) {
                self.run_cell(&id, cx);
            }
        }
    }

    /// `t`, or the cell's button.
    pub(crate) fn ask_cell_target(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let Some(id) = id.or_else(|| self.active_script_cell(cx)) else { return };
        let Some(doc) = self.run_doc() else { return };
        let Some(block) = doc.blocks.iter().find(|b| b.id == id) else { return };
        let request = PickRequest {
            file: doc.file_path.clone(),
            cell: Some(id.clone()),
            current: self.cell_target(doc, block),
            notebook: self.notebook_target(doc),
            follows_notebook: block.target_node_override.is_none(),
        };
        cx.emit(RunbookEvent::PickTarget(request));
    }

    /// `Shift+T`, or the chip of the toolbar.
    pub(crate) fn ask_notebook_target(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.run_doc() else { return };
        let current = self.notebook_target(doc);
        let request = PickRequest { file: doc.file_path.clone(), cell: None, current: current.clone(), notebook: current, follows_notebook: false };
        cx.emit(RunbookEvent::PickTarget(request));
    }

    /// The choice of the picker. Kept while the app runs, not in the file (as Dart).
    pub(crate) fn set_target(&mut self, file: &str, cell: Option<&str>, picked: Option<String>, cx: &mut Context<Self>) {
        match cell {
            None => {
                // The cells that follow the notebook now point elsewhere.
                let followers: Vec<String> = self
                    .tabs
                    .iter()
                    .filter_map(|t| t.doc.as_ref())
                    .filter(|d| d.file_path == file)
                    .flat_map(|d| d.blocks.iter().filter(|b| b.target_node_override.is_none()).map(|b| b.id.clone()))
                    .collect();
                for id in followers {
                    self.forget_sent(file, &id);
                }
                match picked {
                    Some(t) if t != nexus_core::runbook::run::ACTIVE_TAB => self.notebook_targets.insert(file.to_string(), t),
                    _ => self.notebook_targets.remove(file),
                };
            }
            Some(id) => {
                let notebook = resolve_target(None, self.notebook_targets.get(file).map(String::as_str));
                let next = picked.filter(|t| *t != notebook);
                if self.block_of(file, id).is_some_and(|b| b.target_node_override != next) {
                    self.forget_sent(file, id);
                    if let Some(block) = self.block_of(file, id) {
                        block.target_node_override = next;
                    }
                }
            }
        }
        cx.notify();
    }

    fn block_of(&mut self, file: &str, id: &str) -> Option<&mut PlaybookBlock> {
        let tab = self.tabs.iter_mut().find(|t| t.doc.as_ref().is_some_and(|d| d.file_path == file))?;
        tab.doc.as_mut()?.blocks.iter_mut().find(|b| b.id == id)
    }

    pub(crate) fn start_run(&mut self, file: &str, block: &str, cx: &mut Context<Self>) {
        self.running = Some((file.to_string(), block.to_string()));
        self.sent_is_stale = false;
        cx.notify();
    }

    /// The run ended; `sent_to` when it counts as the cell's last run.
    pub(crate) fn finish_run(&mut self, sent_to: Option<String>, cx: &mut Context<Self>) {
        let Some((file, id)) = self.running.take() else { return };
        let sent_to = sent_to.filter(|_| !self.sent_is_stale);
        if let (Some(target), Some(block)) = (sent_to, self.block_of(&file, &id)) {
            block.last_executed_time = Some(Utc::now());
            block.last_executed_target = Some(target);
        }
        cx.notify();
    }

    pub(crate) fn is_sending(&self, file: &str, block: &str) -> bool {
        self.running.as_ref().is_some_and(|(f, b)| f == file && b == block)
    }

    /// What a cell says about its last run is of what it held and where it ran then.
    pub(crate) fn forget_sent(&mut self, file: &str, block: &str) {
        if self.is_sending(file, block) {
            self.sent_is_stale = true;
        }
        if let Some(block) = self.block_of(file, block) {
            block.last_executed_time = None;
            block.last_executed_target = None;
        }
    }

    /// `Enter` with Ctrl or Shift, `t` and `Shift+T`, outside a text field.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_key(&mut self, key: &str, ctrl: bool, shift: bool, alt: bool, held: bool, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        if alt {
            return false;
        }
        match key {
            "enter" if ctrl || shift => {
                if self.take_enter() && !held {
                    self.run_active(cx);
                }
            }
            "t" if !ctrl && shift => self.ask_notebook_target(cx),
            "t" if !ctrl => self.ask_cell_target(None, cx),
            _ => return false,
        }
        true
    }
}
