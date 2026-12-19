//! Changing a notebook (`interactive_runbook_sidebar_document.dart` and the
//! block builders): typing in a block, the block keys, `:w`/`:q`, saving, the
//! find bar and pictures. The work on the blocks themselves is in
//! `nexus_core::runbook::edit`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use gpui::{
    AnyElement, AppContext, ClickEvent, ClipboardEntry, ClipboardItem, Context, Entity, Focusable, HighlightStyle, ImageFormat, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledText, Subscription,
    Task, Window, div, px, svg,
};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use nexus_core::runbook::edit::{self, Deleted};
use nexus_core::runbook::models::{PlaybookBlock, PlaybookBlockType, PlaybookDocument};
use nexus_core::runbook::tree;

use crate::assets::IconName;
use crate::runbook::sidebar::{MONO, RunbookSidebar, tool_button};
use crate::shell::toast::ToastKind;
use crate::theme::palette::AppPalette;

/// Enough rows that a block never scrolls inside itself.
const MAX_ROWS: usize = 100_000;
/// How long "(Saved)" and the short messages stay.
const FLASH: Duration = Duration::from_secs(2);
/// How long a `:` command waits.
const COMMAND_WAIT: Duration = Duration::from_secs(5);

/// The size and time of a file, to tell that someone else wrote it.
pub type Stamp = (Option<SystemTime>, u64);

pub fn stamp(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| (m.modified().ok(), m.len()))
}

/// The block being typed in.
pub struct Editor {
    pub block: String,
    pub state: Entity<TextareaState>,
    _changes: Subscription,
}

pub struct Find {
    pub input: Entity<InputState>,
    pub current: usize,
    pub matches: Vec<(usize, usize)>,
    query: String,
    _changes: Subscription,
}

#[derive(Default)]
pub struct Editing {
    pub editor: Option<Editor>,
    pub find: Option<Find>,
    /// `_clipboardBlock`: what `y` and delete keep for `p`.
    clipboard: Option<PlaybookBlock>,
    /// Deleted blocks and the file each came from.
    deleted: Vec<(String, Deleted)>,
    /// `_vimCommand`.
    pub command: String,
    status: String,
    command_timer: Option<Task<()>>,
    status_timer: Option<Task<()>>,
    saved_timer: Option<Task<()>>,
    /// When `:q` closed a tab: an Enter right after it is not for what shows now.
    closed: Option<Instant>,
}

/// What the find bar marks in one block.
pub struct Marks<'a> {
    pub query: &'a str,
    /// Which match of this block is the current one.
    pub active: Option<usize>,
    pub palette: &'static AppPalette,
}

impl Marks<'_> {
    /// `text` with its matches marked; `first` is how many matches of the block
    /// came before it. Also how many it has.
    pub fn text(&self, text: &str, first: usize) -> (AnyElement, usize) {
        let ranges = edit::match_ranges(text, self.query.trim());
        let shared = SharedString::from(text.to_string());
        if ranges.is_empty() {
            return (shared.into_any_element(), 0);
        }
        let count = ranges.len();
        let marks: Vec<_> = ranges
            .into_iter()
            .enumerate()
            .map(|(i, range)| {
                let strength = if self.active == Some(first + i) { 0.65 } else { 0.25 };
                (range, HighlightStyle { background_color: Some(self.palette.accent.with_alpha(strength).hsla()), ..Default::default() })
            })
            .collect();
        (StyledText::new(shared).with_highlights(marks).into_any_element(), count)
    }
}

/// The text field of a block, in the style around it.
pub fn editor_field(state: &Entity<TextareaState>) -> AnyElement {
    Textarea::new(state).appearance(false).bordered(false).into_any_element()
}

fn picture_extension(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Png => Some("png"),
        ImageFormat::Jpeg => Some("jpg"),
        ImageFormat::Gif => Some("gif"),
        ImageFormat::Bmp => Some("bmp"),
        ImageFormat::Webp => Some("webp"),
        _ => None,
    }
}

impl RunbookSidebar {
    fn doc(&self) -> Option<&PlaybookDocument> {
        self.tabs.get(self.active.wrapping_sub(1))?.doc.as_ref()
    }

    fn doc_mut(&mut self) -> Option<&mut PlaybookDocument> {
        let i = self.active.wrapping_sub(1);
        self.tabs.get_mut(i)?.doc.as_mut()
    }

    /// The block the block keys work on: the selected one, the last selected, else the first.
    fn target_index(&self) -> Option<usize> {
        let doc = self.doc()?;
        let id = self.sel_block.as_ref().or(self.last_block.as_ref());
        id.and_then(|id| edit::index_of(doc, id)).or_else(|| (!doc.blocks.is_empty()).then_some(0))
    }

    fn target_id(&self) -> Option<String> {
        let index = self.target_index()?;
        Some(self.doc()?.blocks[index].id.clone())
    }

    fn select_id(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(index) = self.doc().and_then(|d| edit::index_of(d, &id)) {
            self.select_block(index, cx);
        }
    }

    // ---- typing in a block ----

    /// The keyboard is in a block or in the find field.
    pub(crate) fn typing(&self, window: &Window, cx: &gpui::App) -> bool {
        self.editor_focused(window, cx) || self.find_focused(window, cx)
    }

    fn editor_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.editing.editor.as_ref().is_some_and(|e| e.state.read(cx).focus_handle(cx).is_focused(window))
    }

    fn find_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.editing.find.as_ref().is_some_and(|f| f.input.read(cx).focus_handle(cx).is_focused(window))
    }

    pub(crate) fn start_edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(content) = self.doc().and_then(|d| edit::index_of(d, id).map(|i| d.blocks[i].content.clone())) else { return };
        self.sel_block = Some(id.to_string());
        self.last_block = Some(id.to_string());
        if let Some(e) = self.editing.editor.as_ref().filter(|e| e.block == id) {
            e.state.update(cx, |s, cx| s.focus(window, cx));
            return;
        }
        let end = content.len();
        let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, MAX_ROWS).default_value(content));
        let block = id.to_string();
        let changes = cx.subscribe_in(&state, window, move |this, state, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let value = state.read(cx).value().to_string();
                this.set_content(&block, value, cx);
            }
            // Another window in front sends a blur too, with the keyboard still here.
            InputEvent::Blur
                if this.editing.editor.as_ref().is_some_and(|e| e.block == block) && !state.read(cx).focus_handle(cx).is_focused(window) =>
            {
                this.editing.editor = None;
                cx.notify();
            }
            _ => {}
        });
        state.update(cx, |s, cx| {
            s.focus(window, cx);
            s.set_selected_range(end..end, cx);
        });
        self.editing.editor = Some(Editor { block: id.to_string(), state, _changes: changes });
        cx.notify();
    }

    fn end_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing.editor = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn set_content(&mut self, id: &str, value: String, cx: &mut Context<Self>) {
        let Some(doc) = self.doc_mut() else { return };
        let Some(index) = edit::index_of(doc, id) else { return };
        if doc.blocks[index].content != value {
            doc.blocks[index].content = value;
            doc.is_modified = true;
            let file = doc.file_path.clone();
            self.forget_sent(&file, id);
            cx.notify();
        }
    }

    pub(crate) fn toggle_task(&mut self, id: &str, line: usize, cx: &mut Context<Self>) {
        let Some(content) = self.doc().and_then(|d| edit::index_of(d, id).map(|i| edit::toggle_task(&d.blocks[i].content, line))) else { return };
        self.set_content(id, content, cx);
        self.select_id(id.to_string(), cx);
    }

    /// What is selected in the field of this block.
    pub(crate) fn editor_selection(&self, id: &str, cx: &gpui::App) -> Option<(usize, usize)> {
        let editor = self.editing.editor.as_ref().filter(|e| e.block == id)?;
        let range = editor.state.read(cx).selected_range();
        Some((range.start, range.end))
    }

    // ---- blocks ----

    pub(crate) fn insert_block(&mut self, at: usize, kind: PlaybookBlockType, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        self.end_edit(window, cx);
        let id = edit::insert(self.doc_mut()?, at, kind);
        self.select_id(id.clone(), cx);
        Some(id)
    }

    /// `_insertBlockRelativeToSelection`.
    fn insert_beside(&mut self, kind: PlaybookBlockType, above: bool, then_edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.sel_block.as_ref().or(self.last_block.as_ref()).and_then(|id| edit::index_of(self.doc()?, id));
        let at = match selected {
            Some(i) if above => i,
            Some(i) => i + 1,
            None if above => 0,
            None => usize::MAX,
        };
        if let Some(id) = self.insert_block(at, kind, window, cx)
            && then_edit
        {
            self.start_edit(&id, window, cx);
        }
    }

    pub(crate) fn delete_block(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.end_edit(window, cx);
        let moves = self.sel_block.as_deref() == Some(id) || self.last_block.as_deref() == Some(id);
        let Some(doc) = self.doc_mut() else { return };
        let file = doc.file_path.clone();
        let Some((deleted, next)) = edit::delete(doc, id) else { return };
        self.editing.clipboard = Some(deleted.block.clone());
        self.editing.deleted.push((file, deleted));
        if moves {
            self.sel_block = None;
            self.last_block = None;
            if let Some(next) = next {
                self.select_id(next, cx);
            }
        }
        self.flash("Deleted block (u to undo, p to paste)", cx);
    }

    pub(crate) fn forget_deleted(&mut self, file: &str) {
        self.editing.deleted.retain(|(f, _)| f != file);
    }

    fn undo_delete(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.doc().map(|d| d.file_path.clone()) else { return };
        let Some(at) = self.editing.deleted.iter().rposition(|(f, _)| *f == file) else {
            return self.flash("Nothing to undo", cx);
        };
        let (_, deleted) = self.editing.deleted.remove(at);
        let Some(doc) = self.doc_mut() else { return };
        let id = edit::restore(doc, deleted);
        self.select_id(id, cx);
        self.flash("Restored deleted block", cx);
    }

    fn copy_block(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.target_index() else { return };
        self.editing.clipboard = self.doc().map(|d| d.blocks[index].clone());
        self.flash("Yanked block (p to paste)", cx);
    }

    fn paste_block(&mut self, above: bool, cx: &mut Context<Self>) {
        let Some(block) = self.editing.clipboard.clone() else {
            return self.flash("Clipboard is empty", cx);
        };
        let at = self.target_index().map_or(0, |i| if above { i } else { i + 1 });
        let Some(doc) = self.doc_mut() else { return };
        let id = edit::insert_copy(doc, at, &block);
        self.select_id(id, cx);
        self.flash(if above { "Pasted block above" } else { "Pasted block below" }, cx);
    }

    fn duplicate_block(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.target_index() else { return };
        let Some(doc) = self.doc_mut() else { return };
        let original = doc.blocks[index].clone();
        let id = edit::insert_copy(doc, index + 1, &original);
        self.select_id(id, cx);
        self.flash("Duplicated block", cx);
    }

    fn move_block(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(id) = self.target_id() else { return };
        let Some(doc) = self.doc_mut() else { return };
        if edit::move_by(doc, &id, delta) {
            self.select_id(id, cx);
            self.flash(if delta < 0 { "Moved block up" } else { "Moved block down" }, cx);
        }
    }

    // ---- keys ----

    /// The keys that work while typing too. True when used.
    pub(crate) fn editing_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        let ctrl = m.control || m.platform;
        if key == "enter" && !ctrl && self.editing.closed.take().is_some_and(|at| at.elapsed() < Duration::from_millis(500)) {
            return true;
        }
        if self.doc().is_none() {
            return false;
        }
        if key == "escape" {
            if self.editor_focused(window, cx) {
                self.end_edit(window, cx);
                return true;
            }
            if self.find_focused(window, cx) {
                self.close_find(window, cx);
                return true;
            }
        }
        if ctrl && !m.alt && !m.shift {
            match key {
                "s" => {
                    self.save_active(cx);
                    return true;
                }
                "f" => {
                    self.open_find(window, cx);
                    return true;
                }
                _ => {}
            }
        }
        if ctrl && m.alt {
            match key {
                "a" | "b" => {
                    let kind = if m.shift { PlaybookBlockType::Text } else { PlaybookBlockType::ScriptCell };
                    self.insert_beside(kind, key == "a", true, window, cx);
                    return true;
                }
                "d" if !m.shift => {
                    if let Some(id) = self.target_id() {
                        self.delete_block(&id, window, cx);
                    }
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    /// The block keys of a document that is not being typed in.
    pub(crate) fn block_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        if self.run_key(key, m.control || m.platform, m.shift, m.alt, e.is_held, window, cx) {
            return true;
        }
        if m.control || m.platform {
            if m.alt || m.shift {
                return false;
            }
            match key {
                "d" => self.duplicate_block(cx),
                "z" => self.undo_delete(cx),
                _ => return false,
            }
            return true;
        }
        if m.alt {
            match key {
                "up" if !m.shift => self.move_block(-1, cx),
                "down" if !m.shift => self.move_block(1, cx),
                _ => return false,
            }
            return true;
        }
        match (key, m.shift) {
            ("a" | "b", shift) => {
                let kind = if shift { PlaybookBlockType::Text } else { PlaybookBlockType::ScriptCell };
                self.insert_beside(kind, key == "a", false, window, cx);
            }
            ("y", false) => self.copy_block(cx),
            ("p", above) => self.paste_block(above, cx),
            ("u", false) => self.undo_delete(cx),
            ("k", true) => self.move_block(-1, cx),
            ("j", true) => self.move_block(1, cx),
            ("d", false) => {
                if let Some(id) = self.target_id() {
                    self.delete_block(&id, window, cx);
                }
            }
            ("enter", false) => {
                let Some(id) = self.target_id() else { return false };
                self.select_id(id.clone(), cx);
                self.start_edit(&id, window, cx);
            }
            _ => return false,
        }
        true
    }

    // ---- `:w` and `:q` ----

    fn set_command(&mut self, command: String, wait: Duration, cx: &mut Context<Self>) {
        self.editing.command = command;
        self.editing.command_timer = (!self.editing.command.is_empty()).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |s, cx| {
                    s.editing.command.clear();
                    cx.notify();
                });
            })
        });
        cx.notify();
    }

    fn quit_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_active_tab(window, cx);
        self.editing.closed = Some(Instant::now());
    }

    /// The `:` commands. True when the key was one of theirs.
    pub(crate) fn command_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        if m.control || m.platform || m.alt {
            return false;
        }
        let key = e.keystroke.key.as_str();
        // What was typed, when it was a character.
        let typed: Option<String> = e.keystroke.key_char.clone().or_else(|| match key {
            "space" => Some(" ".into()),
            _ if key.chars().count() == 1 => Some(if m.shift { key.to_uppercase() } else { key.to_string() }),
            _ => None,
        });
        let colon = typed.as_deref() == Some(":") || (key == ";" && m.shift);
        let command = self.editing.command.clone();
        if command.is_empty() {
            if colon {
                self.set_command(":".into(), COMMAND_WAIT, cx);
            }
            return colon;
        }
        if matches!(key, "shift" | "control" | "alt") {
            return true;
        }
        if key == "escape" {
            self.set_command(String::new(), COMMAND_WAIT, cx);
            return true;
        }
        if key == "backspace" {
            let mut next = command;
            next.pop();
            self.set_command(next, COMMAND_WAIT, cx);
            return true;
        }
        if let Some(name) = command.strip_prefix(":w ") {
            if key == "enter" {
                let name = name.to_string();
                self.set_command(String::new(), COMMAND_WAIT, cx);
                if name.trim().is_empty() {
                    self.save_active(cx);
                } else {
                    self.save_new(&name, window, cx);
                }
                return true;
            }
            if let Some(c) = typed.filter(|c| !c.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])) {
                self.set_command(format!("{command}{c}"), COMMAND_WAIT, cx);
            }
            return true;
        }
        let typed = typed.unwrap_or_default();
        match (command.as_str(), typed.as_str()) {
            (":", "w") => {
                // Saved at once; a name or `q` may follow.
                if self.save_active(cx) {
                    self.set_command(":w".into(), FLASH, cx);
                } else {
                    self.set_command(String::new(), FLASH, cx);
                }
                true
            }
            (":", "q") => {
                self.set_command(String::new(), FLASH, cx);
                self.quit_tab(window, cx);
                true
            }
            (":w", " ") => {
                self.set_command(":w ".into(), COMMAND_WAIT, cx);
                true
            }
            (":w", "q") => {
                self.set_command(String::new(), FLASH, cx);
                self.quit_tab(window, cx);
                true
            }
            _ => {
                self.set_command(String::new(), FLASH, cx);
                key == "enter"
            }
        }
    }

    // ---- saving ----

    pub(crate) fn flash(&mut self, message: &str, cx: &mut Context<Self>) {
        self.editing.status = message.to_string();
        self.editing.status_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLASH).await;
            let _ = this.update(cx, |s, cx| {
                s.editing.status.clear();
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn show_saved(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        for tab in &mut self.tabs {
            tab.saved = tab.path == path;
        }
        self.editing.saved_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLASH).await;
            let _ = this.update(cx, |s, cx| {
                s.tabs.iter_mut().for_each(|t| t.saved = false);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// `_saveDocument`. A file that someone else wrote since it was read is not
    /// written over without a second ask.
    pub(crate) fn save_active(&mut self, cx: &mut Context<Self>) -> bool {
        let i = self.active.wrapping_sub(1);
        let Some(tab) = self.tabs.get_mut(i) else { return false };
        let Some(doc) = &mut tab.doc else { return false };
        let now = stamp(&tab.path);
        if now.is_some() && now != tab.stamp {
            tab.stamp = now;
            let message = format!("\"{}\" changed on disk since it was opened. Save again to write over it.", tab.name);
            self.toast(message, ToastKind::Error, cx);
            return false;
        }
        // A Word file is written again only for a change: writing it drops what the blocks do
        // not hold (tables, pictures, formatting).
        let untouched = !doc.is_modified && now.is_some() && tree::extension(&tab.name) == ".docx";
        match if untouched { Ok(()) } else { edit::save(doc, &tab.path) } {
            Ok(()) => {
                doc.is_modified = false;
                tab.stamp = stamp(&tab.path);
                let path = tab.path.clone();
                self.show_saved(path, cx);
                true
            }
            Err(e) => {
                self.toast(e.to_string(), ToastKind::Error, cx);
                false
            }
        }
    }

    /// `_saveToNewFile`.
    fn save_new(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active.wrapping_sub(1)) else { return };
        let (Some(doc), Some(dir)) = (&tab.doc, tab.path.parent()) else { return };
        let dir = dir.to_path_buf();
        match edit::save_as(doc, &dir, name) {
            Ok(path) => {
                self.expanded.insert(tree::normalize(&dir));
                self.reload();
                self.open_file(&path, window, cx);
                self.show_saved(path, cx);
            }
            Err(e) => self.toast(e.to_string(), ToastKind::Error, cx),
        }
    }

    // ---- pictures ----

    /// The text block a picture would go in.
    fn picture_block(&self) -> Option<String> {
        let doc = self.doc()?;
        let id = self.sel_block.as_ref().or(self.last_block.as_ref())?;
        doc.blocks.iter().any(|b| b.id == *id && b.block_type == PlaybookBlockType::Text).then(|| id.clone())
    }

    /// `_insertImage`: `save` puts the file beside the notebook and gives its
    /// reference, which goes on a line of its own.
    fn add_picture(
        &mut self,
        id: &str,
        save: impl FnOnce(&Path) -> Result<String, nexus_core::files::local::FilesError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.tabs.get(self.active.wrapping_sub(1)).map(|t| t.path.clone()) else { return };
        let Some(content) = self.doc().and_then(|d| edit::index_of(d, id).map(|i| d.blocks[i].content.clone())) else { return };
        let reference = match save(&path) {
            Ok(reference) => reference,
            Err(e) => return self.toast(format!("Could not add image: {e}"), ToastKind::Error, cx),
        };
        let editor = self.editing.editor.as_ref().filter(|e| e.block == id).map(|e| e.state.clone());
        let at = editor.as_ref().map_or(content.len(), |s| s.read(cx).cursor());
        let (next, cursor) = edit::insert_line(&content, at, &edit::image_line(&reference));
        if let Some(state) = editor {
            let text = next.clone();
            state.update(cx, |s, cx| {
                s.set_value(text, window, cx);
                s.set_selected_range(cursor..cursor, cx);
            });
        }
        self.set_content(id, next, cx);
        self.reload();
    }

    /// Ctrl+V in a text block with a picture on the clipboard. False lets the field paste.
    pub(crate) fn paste_picture(&mut self, id: &str, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if item.text().is_some_and(|t| !t.is_empty()) {
            return false;
        }
        let Some(picture) = item.entries().iter().find_map(|e| match e {
            ClipboardEntry::Image(picture) => Some(picture.clone()),
            _ => None,
        }) else {
            return false;
        };
        match picture_extension(picture.format) {
            Some(ext) => self.add_picture(id, |path| edit::save_image(path, &picture.bytes, ext, chrono::Local::now()), window, cx),
            None => self.toast("Could not add image: this kind of picture is not supported.", ToastKind::Error, cx),
        }
        true
    }

    pub(crate) fn insert_picture_file(&mut self, id: &str, source: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.add_picture(id, |path| edit::import_image(path, source, chrono::Local::now()), window, cx);
    }

    /// `_insertImageFromDialog`.
    fn pick_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.picture_block() else { return };
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Insert Image".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(source) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |s, window, cx| s.insert_picture_file(&id, &source, window, cx));
        })
        .detach();
    }

    // ---- find ----

    pub(crate) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.find.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in file..."));
            let changes = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { shift, .. } => this.step_match(if *shift { -1 } else { 1 }, cx),
                _ => {}
            });
            self.editing.find = Some(Find { input, current: 0, matches: Vec::new(), query: String::new(), _changes: changes });
        }
        self.editing.editor = None;
        if let Some(find) = &self.editing.find {
            find.input.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    pub(crate) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing.find = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn query(&self, cx: &gpui::App) -> String {
        self.editing.find.as_ref().map(|f| f.input.read(cx).value().trim().to_string()).unwrap_or_default()
    }

    pub(crate) fn active_match(&self) -> Option<(usize, usize)> {
        let find = self.editing.find.as_ref()?;
        find.matches.get(find.current).copied()
    }

    /// The matches follow what is shown and what was typed.
    pub(crate) fn follow_find(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let matches = self.doc().map(|d| edit::find(d, &query)).unwrap_or_default();
        let Some(find) = &mut self.editing.find else { return };
        let fresh = find.query != query;
        find.query = query;
        find.matches = matches;
        find.current = if fresh { 0 } else { find.current.min(find.matches.len().saturating_sub(1)) };
        if fresh && let Some((block, _)) = find.matches.first() {
            // The bar of buttons is the first child of the scroll area.
            self.doc_scroll.scroll_to_item(block + 1);
        }
    }

    pub(crate) fn step_match(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(find) = &mut self.editing.find else { return };
        let total = find.matches.len() as isize;
        if total == 0 {
            return;
        }
        find.current = (find.current as isize + delta).rem_euclid(total) as usize;
        self.doc_scroll.scroll_to_item(find.matches[find.current].0 + 1);
        cx.notify();
    }

    // ---- drawing ----

    /// `_buildFindBar`.
    pub(crate) fn find_bar(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.editing.find.as_ref()?;
        let total = find.matches.len();
        let current = if total == 0 { 0 } else { find.current + 1 };
        let step = |delta: isize| {
            let weak = cx.entity().downgrade();
            move |_: &mut Window, cx: &mut gpui::App| {
                let _ = weak.update(cx, |s, cx| s.step_match(delta, cx));
            }
        };
        let weak = cx.entity().downgrade();
        Some(
            div()
                .debug_selector(|| "runbook_find_bar".to_string())
                .flex_shrink_0()
                .px(px(8.0))
                .py(px(4.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .bg(p.surface.hsla())
                .border_b_1()
                .border_color(p.input_border.hsla())
                .child(svg().path(IconName::Search.path()).size(px(15.0)).flex_shrink_0().text_color(p.dim_text(0.6).hsla()))
                .child(div().flex_1().min_w_0().child(Input::new(&find.input)))
                .child(
                    div()
                        .font_family(MONO)
                        .text_size(px(11.0))
                        .text_color(if total > 0 { p.primary } else { p.dim_text(0.6) }.hsla())
                        .child(format!("{current}/{total}")),
                )
                .child(tool_button("runbook_find_previous", IconName::KeyboardArrowUp, 16.0, "Previous match", total > 0, false, p, step(-1)))
                .child(tool_button("runbook_find_next", IconName::KeyboardArrowDown, 16.0, "Next match", total > 0, false, p, step(1)))
                .child(tool_button("runbook_find_close", IconName::Close, 14.0, "Close find", true, false, p, move |window, cx| {
                    let _ = weak.update(cx, |s, cx| s.close_find(window, cx));
                }))
                .into_any_element(),
        )
    }

    pub(crate) fn image_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.global::<crate::theme::Theme>().palette();
        let weak = cx.entity().downgrade();
        let enabled = self.picture_block().is_some();
        let button = tool_button("notebook_insert_image_button", IconName::ImageOutlined, 15.0, "Insert Image…", enabled, false, p, move |window, cx| {
            let _ = weak.update(cx, |s, cx| s.pick_picture(window, cx));
        });
        // A press here leaves the keyboard, and so the cursor, in the block.
        div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(button).into_any_element()
    }

    /// The `:` command being typed and the short message of the last block key.
    pub(crate) fn command_chips(&self, p: &'static AppPalette) -> Vec<AnyElement> {
        [("vim_command_indicator", &self.editing.command, p.primary), ("vim_status_indicator", &self.editing.status, p.accent)]
            .into_iter()
            .filter(|(_, text, _)| !text.is_empty())
            .map(|(key, text, color)| {
                div()
                    .debug_selector(move || key.to_string())
                    .flex_shrink_0()
                    .ml(px(6.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(color.with_alpha(0.6).hsla())
                    .font_family(MONO)
                    .text_size(px(11.0))
                    .text_color(color.hsla())
                    .child(SharedString::from(text.clone()))
                    .into_any_element()
            })
            .collect()
    }

    /// The two buttons of one insertion bar.
    fn insert_pill(&self, name: String, at: usize, tall: bool, p: &'static AppPalette, cx: &mut Context<Self>) -> gpui::Div {
        let button = |kind: PlaybookBlockType, icon: IconName, label: &'static str, cx: &mut Context<Self>| {
            let word = if kind == PlaybookBlockType::ScriptCell { "script" } else { "text" };
            let key = format!("{name}_{word}");
            let selector = key.clone();
            div()
                .id(SharedString::from(key))
                .debug_selector(move || selector)
                .px(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .rounded(px(10.0))
                .cursor_pointer()
                .hover(|s| s.bg(p.input_border.with_alpha(0.4).hsla()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.insert_block(at, kind, window, cx);
                }))
                .child(svg().path(icon.path()).size(px(if tall { 15.0 } else { 12.0 })).text_color(p.primary.hsla()))
                .child(div().font_family(MONO).text_size(px(11.0)).text_color(p.text.hsla()).child(label))
        };
        let script = button(PlaybookBlockType::ScriptCell, IconName::Terminal, "Script", cx);
        let text = button(PlaybookBlockType::Text, IconName::DescriptionOutlined, "Text", cx);
        div()
            .h(px(if tall { 26.0 } else { 16.0 }))
            .flex()
            .flex_row()
            .items_center()
            .px(px(4.0))
            .rounded(px(13.0))
            .border_1()
            .border_color(p.input_border.hsla())
            .bg(p.surface.hsla())
            .child(script)
            .child(text)
    }

    /// `_buildTopActionBar`: a new block at the start (after the first one, as Dart).
    pub(crate) fn top_action_bar(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let at = if self.doc().is_none_or(|d| d.blocks.is_empty()) { 0 } else { 1 };
        div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .justify_center()
            .child(self.insert_pill("runbook_top_add".into(), at, true, p, cx))
            .into_any_element()
    }

    /// `_HoverablePlaybookBlockContainer`: selecting, typing on a click, and on
    /// hover the delete button and the two insertion bars.
    pub(crate) fn block_frame(&self, index: usize, id: &str, body: AnyElement, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let group = SharedString::from(format!("runbook-block-{index}"));
        let editing = self.editing.editor.as_ref().is_some_and(|e| e.block == id);
        let (press, open, remove) = (id.to_string(), id.to_string(), id.to_string());
        let strip = |side: &'static str, at: usize, cx: &mut Context<Self>| {
            let hover = SharedString::from(format!("runbook-{side}-{index}"));
            let pill = self.insert_pill(format!("add_{side}_{index}"), at, false, p, cx);
            div().absolute().left_0().right_0().flex().justify_center().child(
                div()
                    .group(hover.clone())
                    .w(px(200.0))
                    .h(px(16.0))
                    .flex()
                    .justify_center()
                    .child(pill.opacity(0.0).group_hover(hover, |s| s.opacity(1.0))),
            )
        };
        let above = strip("above", index, cx).top_0();
        let below = strip("below", index + 1, cx).bottom_0();
        let delete = div()
            .id(("runbook-block-delete", index))
            .debug_selector(move || format!("runbook_delete_{index}"))
            .absolute()
            .top(px(8.0))
            .right(px(2.0))
            .size(px(22.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.0))
            .cursor_pointer()
            .opacity(0.0)
            .group_hover(group.clone(), |s| s.opacity(1.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.delete_block(&remove, window, cx);
            }))
            .child(svg().path(IconName::DeleteOutlineRounded.path()).size(px(15.0)).text_color(p.error.with_alpha(0.85).hsla()));
        div()
            .id(("runbook-block", index))
            .debug_selector(move || format!("runbook_block_{index}"))
            .group(group)
            .relative()
            .w_full()
            .flex_shrink_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    // A press in the field being typed in leaves the keyboard there.
                    if !editing {
                        window.focus(&this.focus, cx);
                        this.last_block = Some(press.clone());
                        this.sel_block = Some(press.clone());
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .id(("runbook-body", index))
                    .debug_selector(move || format!("runbook_body_{index}"))
                    .w_full()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.start_edit(&open, window, cx)))
                    .child(body),
            )
            .child(above)
            .child(below)
            .child(delete)
            .into_any_element()
    }
}
