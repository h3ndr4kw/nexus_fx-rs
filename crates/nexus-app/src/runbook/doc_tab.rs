//! The document tab: the blocks of an open file, to read
//! (`_buildDocumentTab` and the block builders of
//! `interactive_runbook_sidebar_view.dart`, `script_cell_widget.dart`).
//! What changes them is in `editing.rs`; running comes after.

use std::path::Path;

use gpui::{
    AnyElement, ClickEvent, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, relative, svg,
};
use gpui_component::input::{Textarea, TextareaState};
use nexus_core::runbook::models::{PlaybookBlock, PlaybookBlockType};

use crate::assets::IconName;
use crate::runbook::editing::{Marks, editor_field};
use crate::runbook::files_tab::file_icon;
use crate::runbook::md_view::{MdTheme, markdown_view};
use crate::runbook::sidebar::{Look, MONO, RunbookSidebar};
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::AppPalette;

/// The left and right padding of the document (`_documentPadding`).
const PAD_LEFT: f32 = 14.0;
const PAD_RIGHT: f32 = 18.0;

impl RunbookSidebar {
    fn current_doc_len(&self) -> usize {
        self.tabs.get(self.active.wrapping_sub(1)).and_then(|t| t.doc.as_ref()).map_or(0, |d| d.blocks.len())
    }

    fn block_id_at(&self, index: usize) -> Option<String> {
        self.tabs.get(self.active.wrapping_sub(1))?.doc.as_ref()?.blocks.get(index).map(|b| b.id.clone())
    }

    fn block_index(&self, id: &str) -> Option<usize> {
        self.tabs.get(self.active.wrapping_sub(1))?.doc.as_ref()?.blocks.iter().position(|b| b.id == id)
    }

    /// `_selectBlockAtIndex`.
    pub fn select_block(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(id) = self.block_id_at(index) else { return };
        self.sel_block = Some(id.clone());
        self.last_block = Some(id);
        self.doc_scroll.scroll_to_item(index + 1);
        cx.notify();
    }

    /// `_moveDocumentBlockSelection`.
    fn move_block_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.current_doc_len();
        if len == 0 {
            return;
        }
        let current = self.sel_block.clone().or_else(|| self.last_block.clone()).and_then(|id| self.block_index(&id));
        let target = match current {
            None if delta > 0 => {
                // The first script cell, else the first block.
                let doc = self.tabs[self.active - 1].doc.as_ref().unwrap();
                doc.blocks.iter().position(|b| b.block_type == PlaybookBlockType::ScriptCell).unwrap_or(0)
            }
            None => len - 1,
            Some(i) => (i as isize + delta).clamp(0, len as isize - 1) as usize,
        };
        self.select_block(target, cx);
    }

    /// The keys of a document that is not being typed in (`_handleDocumentKey`).
    pub(crate) fn document_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        if self.tabs.get(self.active.wrapping_sub(1)).is_none_or(|t| t.doc.is_none()) {
            return false;
        }
        if self.command_key(e, window, cx) || self.block_key(e, window, cx) {
            return true;
        }
        if m.control || m.platform || m.alt {
            return false;
        }
        if key == "escape" {
            if self.editing.find.is_some() {
                self.close_find(window, cx);
            } else if self.sel_block.is_some() {
                self.last_block = self.sel_block.take();
                cx.notify();
            }
            return true;
        }
        let pending_g = std::mem::take(&mut self.pending_g);
        match (key, m.shift) {
            ("g", true) => {
                let last = self.current_doc_len().saturating_sub(1);
                self.select_block(last, cx);
            }
            ("g", false) => {
                if pending_g {
                    self.select_block(0, cx);
                } else {
                    self.pending_g = true;
                }
            }
            ("j" | "down", false) => self.move_block_selection(1, cx),
            ("k" | "up", false) => self.move_block_selection(-1, cx),
            _ => return false,
        }
        true
    }

    /// `_documentPadding`: the notebook sits in a column no wider than the
    /// "Max content width" setting (0 is the full width).
    fn document_padding(max_width: f64, available: f32) -> (f32, f32) {
        let mut extra = 0.0;
        if max_width > 0.0 && available.is_finite() && available > 0.0 {
            let content = available - PAD_LEFT - PAD_RIGHT;
            if content as f64 > max_width {
                extra = (content - max_width as f32) / 2.0;
            }
        }
        (PAD_LEFT + extra, PAD_RIGHT + extra)
    }

    pub(crate) fn document_tab(&mut self, look: &Look, p: &'static AppPalette, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let index = self.active - 1;
        let tab = &self.tabs[index];
        if let Some(message) = &tab.error {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .p(px(24.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(svg().path(IconName::ErrorOutline.path()).size(px(36.0)).text_color(p.error.hsla()))
                        .child(
                            div()
                                .mt(px(12.0))
                                .font_family(MONO)
                                .text_size(px(13.0))
                                .text_color(p.error.hsla())
                                .text_center()
                                .child(SharedString::from(message.clone())),
                        ),
                )
                .into_any_element();
        }
        let Some(doc) = &tab.doc else { return div().into_any_element() };
        let target = doc.blocks.iter().any(|b| b.block_type == PlaybookBlockType::ScriptCell).then(|| self.shown_target(self.notebook_target(doc)));
        let toolbar = self.document_toolbar(&tab.name, doc.is_modified, tab.saved, target, look, p, cx);
        let find_bar = self.find_bar(p, cx);
        let query = self.query(cx);
        let active_match = self.active_match();
        let width = self.width.get();
        let (left, right) = Self::document_padding(look.max_width, width);
        let base = Path::new(&doc.file_path).parent().map(Path::to_path_buf);
        let theme = MdTheme {
            palette: p,
            text_font: look.typography.text_font.clone().into(),
            code_font: look.typography.code_font.clone().into(),
            size: look.typography.scaled_text_size() as f32,
            line_height: look.typography.text_line_height as f32,
        };
        let ids: Vec<String> = doc.blocks.iter().map(|b| b.id.clone()).collect();
        let blocks: Vec<AnyElement> = doc
            .blocks
            .iter()
            .enumerate()
            .map(|(i, block)| {
                let preceded_by_text = i > 0 && doc.blocks[i - 1].block_type == PlaybookBlockType::Text;
                let followed_by_script = doc.blocks.get(i + 1).is_some_and(|b| b.block_type == PlaybookBlockType::ScriptCell);
                let selected = self.sel_block.as_deref() == Some(block.id.as_str());
                let marks = Marks { query: &query, active: active_match.filter(|(b, _)| *b == i).map(|(_, m)| m), palette: p };
                let editor = self.editing.editor.as_ref().filter(|e| e.block == block.id).map(|e| e.state.clone());
                let body = match block.block_type {
                    PlaybookBlockType::Heading => heading_block(block, look, &marks, editor, p),
                    PlaybookBlockType::Text => {
                        text_block(block, i, look, &theme, base.as_deref(), selected, followed_by_script, &marks, editor, p, cx)
                    }
                    PlaybookBlockType::ScriptCell => {
                        let code = script_cell(block, look, selected, preceded_by_text, &marks, editor, p);
                        let top = if preceded_by_text { 6.0 } else { 14.0 };
                        let overridden = block.target_node_override.is_some();
                        self.script_controls(i, block, self.shown_target(self.cell_target(doc, block)), overridden, top, &doc.file_path, code, p, cx)
                    }
                };
                self.block_frame(i, &ids[i], body, p, cx)
            })
            .collect();
        let top_bar = self.top_action_bar(p, cx);
        let content = div()
            .id("runbook-doc-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.doc_scroll)
            .flex()
            .flex_col()
            .pl(px(left))
            .pr(px(right))
            .pt(px(10.0))
            .pb(px(20.0))
            .child(top_bar)
            .children(blocks);
        let area = div()
            .flex_1()
            .min_h_0()
            // A click beside the blocks leaves the selection.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    if this.sel_block.is_some() {
                        this.last_block = this.sel_block.take();
                        cx.notify();
                    }
                }),
            )
            .child(content);
        div().size_full().flex().flex_col().child(toolbar).children(find_bar).child(area).into_any_element()
    }

    /// `_buildDocumentToolbar`: the file's icon and name, and the zoom chip.
    #[allow(clippy::too_many_arguments)]
    fn document_toolbar(&self, name: &str, modified: bool, saved: bool, target: Option<String>, look: &Look, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let color = if saved {
            p.primary
        } else if modified {
            p.accent
        } else {
            p.text.with_alpha(0.8)
        };
        let label = if saved {
            format!("{name} (Saved)")
        } else if modified {
            format!("{name} (Modified)")
        } else {
            name.to_string()
        };
        let zoomed = (look.zoom - 1.0).abs() > f64::EPSILON;
        let chip = zoomed.then(|| {
            let percent = (look.zoom * 100.0).round() as i64;
            div()
                .id("runbook_zoom_chip")
                .debug_selector(|| "runbook_zoom_chip".to_string())
                .ml(px(6.0))
                .px(px(6.0))
                .py(px(2.0))
                .flex()
                .flex_row()
                .items_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(p.input_border.hsla())
                .cursor_pointer()
                .tooltip(dart_tooltip("Notebook zoom. Ctrl+= / Ctrl+- to change, click to reset."))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_zoom(1.0, cx)))
                .child(svg().path(IconName::ZoomIn.path()).size(px(12.0)).text_color(p.dim_text(0.7).hsla()))
                .child(div().ml(px(3.0)).font_family(MONO).text_size(px(11.0)).text_color(p.dim_text(0.7).hsla()).child(format!("{percent}%")))
        });
        div()
            .flex_shrink_0()
            .px(px(10.0))
            .py(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .bg(p.surface.with_alpha(0.6).hsla())
            .border_b_1()
            .border_color(p.input_border.hsla())
            .child(svg().path(file_icon(name).path()).size(px(14.0)).flex_shrink_0().mr(px(6.0)).text_color(p.primary.hsla()))
            .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(11.0)).text_color(color.hsla()).child(SharedString::from(label)))
            .child(self.image_button(cx))
            .children(target.map(|target| {
                div()
                    .id("runbook_notebook_target")
                    .debug_selector(|| "runbook_notebook_target".to_string())
                    .ml(px(6.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .max_w(px(160.0))
                    .truncate()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(p.input_border.hsla())
                    .cursor_pointer()
                    .font_family(MONO)
                    .text_size(px(11.0))
                    .text_color(p.dim_text(0.8).hsla())
                    .tooltip(dart_tooltip("Where the notebook's cells run (Shift+T)"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask_notebook_target(cx)))
                    .child(SharedString::from(format!("Run on: {target}")))
            }))
            .children(chip)
            .children(self.command_chips(p))
            .into_any_element()
    }
}

/// `_buildHeadingBlock`: H1 and H2 get a rule underneath.
fn heading_block(block: &PlaybookBlock, look: &Look, marks: &Marks, editor: Option<Entity<TextareaState>>, p: &'static AppPalette) -> AnyElement {
    let level = (block.heading_level as usize).clamp(1, 6);
    let size = look.typography.heading_font_size(level) as f32;
    let color = match level {
        1 => p.primary,
        2 => p.accent,
        6 => p.dim_text(0.65),
        _ => p.text,
    };
    let rule = match level {
        1 => Some(p.primary.with_alpha(0.35)),
        2 => Some(p.input_border.with_alpha(0.6)),
        _ => None,
    };
    let weight = if nexus_core::runbook::typography::NotebookTypography::heading_weight(level) >= 700 { gpui::FontWeight::BOLD } else { gpui::FontWeight::SEMIBOLD };
    div()
        .w_full()
        .mt(px(if level <= 2 { 14.0 } else { 10.0 }))
        .mb(px(12.0))
        .when(rule.is_some(), |d| d.pb(px(4.0)).border_b_1().border_color(rule.unwrap().hsla()))
        .child(
            div()
                .w_full()
                .font_family(SharedString::from(look.typography.heading_font.clone()))
                .text_size(px(size))
                .line_height(relative(1.25))
                .font_weight(weight)
                .text_color(color.hsla())
                .child(match editor {
                    Some(state) => editor_field(&state),
                    None if block.content.is_empty() => div().text_color(p.dim_text(0.4).hsla()).child("Heading").into_any_element(),
                    None => marks.text(&block.content, 0).0,
                }),
        )
        .into_any_element()
}

/// `_buildTextBlock`: the text, as Markdown when Settings say so.
#[allow(clippy::too_many_arguments)]
fn text_block(
    block: &PlaybookBlock,
    index: usize,
    look: &Look,
    theme: &MdTheme,
    base: Option<&Path>,
    selected: bool,
    followed_by_script: bool,
    marks: &Marks,
    editor: Option<Entity<TextareaState>>,
    p: &'static AppPalette,
    cx: &mut Context<RunbookSidebar>,
) -> AnyElement {
    let t = &look.typography;
    let size = t.scaled_text_size() as f32;
    let plain = |child: AnyElement| {
        div()
            .w_full()
            .font_family(SharedString::from(t.text_font.clone()))
            .text_size(px(size))
            .line_height(relative(t.text_line_height as f32))
            .text_color(p.text.hsla())
            .child(child)
            .into_any_element()
    };
    let content: AnyElement = if let Some(state) = editor {
        let weak = cx.entity().downgrade();
        let block_id = block.id.clone();
        plain(
            Textarea::new(&state)
                .appearance(false)
                .bordered(false)
                // A picture on the clipboard is saved beside the notebook and written as a line.
                .on_paste(move |item, window, cx| weak.update(cx, |s, cx| s.paste_picture(&block_id, item, window, cx)).unwrap_or(false))
                .into_any_element(),
        )
    } else if block.content.trim().is_empty() {
        plain(div().italic().text_color(p.dim_text(0.4).hsla()).child("Empty text block. Click to write.").into_any_element())
    } else if look.render_markdown && marks.query.is_empty() {
        let weak = cx.entity().downgrade();
        let block_id = block.id.clone();
        markdown_view(
            format!("runbook-md-{index}"),
            &block.content,
            theme,
            base,
            |url, _, cx| {
                // Not a press to type in the block.
                cx.stop_propagation();
                if openable_link(url) {
                    cx.open_url(url)
                }
            },
            move |line, _, cx| {
                let _ = weak.update(cx, |s, cx| s.toggle_task(&block_id, line, cx));
            },
        )
    } else {
        // The source, so that what was found can be marked in it.
        plain(marks.text(&block.content, 0).0)
    };
    // `_HoverablePlaybookBlockContainer`: a frame that shows when the block is selected.
    div()
        .w_full()
        // Room above and below for the insertion bars (Dart keeps 14 px).
        .mt(px(12.0))
        .mb(px(if followed_by_script { 6.0 } else { 12.0 }))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(if selected { p.primary.hsla() } else { gpui::transparent_black() })
        .child(content)
        .into_any_element()
}

/// A link of a notebook opens in the browser when it is a web address or a mail one. A
/// path, a `file:` address or a share would run or read what a file said to.
pub(crate) fn openable_link(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

/// `ScriptCellWidget`, to read: the box with its line numbers. The Send button
/// and the target chip come with running.
fn script_cell(
    block: &PlaybookBlock,
    look: &Look,
    selected: bool,
    preceded_by_text: bool,
    marks: &Marks,
    editor: Option<Entity<TextareaState>>,
    p: &'static AppPalette,
) -> AnyElement {
    let t = &look.typography;
    let size = t.scaled_code_size() as f32;
    let line_height = size * 1.45;
    let lines: Vec<String> = {
        let mut lines = block.lines();
        while lines.len() < 2 {
            lines.push(String::new());
        }
        lines
    };
    let top: Pixels = px(if preceded_by_text { 6.0 } else { 14.0 });
    let numbers = div()
        .flex_shrink_0()
        .px(px(10.0))
        .py(px(10.0))
        .flex()
        .flex_col()
        .items_end()
        .bg(p.background.with_alpha(0.3).hsla())
        .border_r_1()
        .border_color(p.input_border.with_alpha(0.5).hsla())
        .children((0..lines.len().max(1)).map(|n| {
            div().h(px(line_height)).font_family(SharedString::from(t.code_font.clone())).text_size(px(size)).text_color(p.dim_text(0.4).hsla()).child(format!("{}", n + 1))
        }));
    let code = div().flex_1().min_w_0().px(px(10.0)).py(px(10.0)).flex().flex_col();
    let code = match editor {
        Some(state) => code.child(
            div()
                .w_full()
                .font_family(SharedString::from(t.code_font.clone()))
                .text_size(px(size))
                .line_height(px(line_height))
                .text_color(p.text.hsla())
                .child(Textarea::new(&state).appearance(false).bordered(false)),
        ),
        None => {
            let mut found = 0;
            code.children(lines.into_iter().map(|line| {
                let (text, count) = marks.text(&line, found);
                found += count;
                div()
                    .min_h(px(line_height))
                    .font_family(SharedString::from(t.code_font.clone()))
                    .text_size(px(size))
                    .line_height(px(line_height))
                    .text_color(p.text.hsla())
                    .child(text)
            }))
        }
    };
    div()
        .w_full()
        .relative()
        .pt(top)
        .pb(px(14.0))
        .pl(px(48.0))
        // The bar that marks the selected cell.
        .child(div().absolute().left_0().top(top).bottom(px(14.0)).w(px(3.5)).rounded(px(2.0)).when(selected, |d| d.bg(p.primary.hsla())))
        .child(
            div()
                .debug_selector(|| "script_cell_container".to_string())
                .w_full()
                .min_h(px(41.0))
                .flex()
                .flex_row()
                .overflow_hidden()
                .rounded(px(6.0))
                .border_1()
                .border_color(if selected { p.primary } else { p.input_border }.hsla())
                .bg(p.surface.hsla())
                .child(numbers)
                .child(code),
        )
        .into_any_element()
}
