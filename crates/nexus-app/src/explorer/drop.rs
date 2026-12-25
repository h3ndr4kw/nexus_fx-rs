//! Dragging rows to a folder or to the other pane (`Draggable` and
//! `DragTarget` of `file_explorer_view.dart`, `_handleDropOnTarget`,
//! `_canDropIntoDirectory`, `FileExplorerDropActionDialog`; commit eec7d17).
//! A drop in the pane the rows came from moves them into a folder; a drop in
//! the other pane asks whether to copy or move.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    Styled, Window, div, px,
};
use nexus_core::files::transfer::TransferRequest;
use nexus_core::files::{ExplorerFont, FileEntry, NodeTarget};

use crate::assets::IconName;
use crate::explorer::dialogs::display_title;
use crate::explorer::icons::entry_icon;
use crate::explorer::model::{Prefs, Side};
use crate::explorer::ops::same_dir;
use crate::explorer::page::ExplorerPage;
use crate::explorer::view::text_in;
use crate::theme::Theme;
use crate::widgets::app_dialog::{AppDialogSpec, ConfirmSpec, app_button, app_confirm, app_dialog, dialog_layer};
use crate::widgets::dialog::{ModalOptions, close_modal_view, open_modal_with};

/// What is being dragged: the rows, and where they are.
#[derive(Clone)]
pub struct FileDrag {
    pub side: Side,
    pub src: NodeTarget,
    pub src_dir: String,
    pub items: Vec<FileEntry>,
}

/// `_canDropIntoDirectory`: not into the folder the rows are in, not into a
/// row that is being dragged, not into a folder inside one that is.
pub fn can_drop_into(drag: &FileDrag, dest: &NodeTarget, dir: &str) -> bool {
    let local = dest.is_local();
    if drag.src.same_target(dest) && same_dir(&drag.src_dir, dir, local) {
        return false;
    }
    let separator = if local { std::path::MAIN_SEPARATOR } else { '/' };
    drag.items.iter().all(|item| {
        if item.path == dir {
            return false;
        }
        if item.is_dir {
            let prefix = if item.path.ends_with(separator) { item.path.clone() } else { format!("{}{separator}", item.path) };
            return !dir.starts_with(&prefix);
        }
        true
    })
}

/// What follows the pointer (`_buildDragFeedback`).
pub struct DragChip {
    pub name: String,
    pub count: usize,
    pub icon: IconName,
    pub font: ExplorerFont,
}

impl Render for DragChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let text = if self.count > 1 { format!("{} (+{} items)", self.name, self.count) } else { self.name.clone() };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(p.primary.hsla())
            .bg(p.surface.hsla())
            .shadow_md()
            .child(gpui::svg().path(self.icon.path()).size(px(16.0)).text_color(p.text.hsla()))
            .child(text_in(self.font, 12.0).font_weight(FontWeight::BOLD).text_color(p.primary_text().hsla()).child(text))
    }
}

impl FileDrag {
    /// The chip for this drag: the name of the row under the pointer.
    pub fn chip(&self, cx: &mut App, prefs: Prefs) -> gpui::Entity<DragChip> {
        let first = self.items.first();
        let icon = first.map(|e| entry_icon(e, prefs.icons).0).unwrap_or(IconName::FolderRounded);
        let name = first.map(|e| e.name.clone()).unwrap_or_default();
        let count = self.items.len();
        cx.new(|_| DragChip { name, count, icon, font: prefs.font })
    }
}

/// The answer of the drop dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drop {
    Copy,
    Move,
    Cancel,
}

type Answer = Rc<dyn Fn(Drop, &mut Window, &mut App)>;

/// `FileExplorerDropActionDialog`: Copy, Move or Cancel. `c`, `m` and
/// `Esc`/`q` answer at once.
struct DropDialog {
    title: gpui::SharedString,
    message: gpui::SharedString,
    target: gpui::SharedString,
    focus: [FocusHandle; 3],
    answer: Answer,
}

impl Render for DropDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let content = div()
            .flex()
            .flex_col()
            .child(div().font_weight(FontWeight::MEDIUM).child(self.message.clone()))
            .child(div().mt(px(6.0)).text_size(px(12.0)).text_color(p.text.hsla()).child(self.target.clone()));
        let button = |id: &'static str, label: &'static str, what: Drop, focus: &FocusHandle, cx: &mut Context<Self>| {
            let (answer, view): (Answer, AnyView) = (self.answer.clone(), cx.entity().into());
            app_button(id, label, move |window, cx| {
                close_modal_view(window, cx, &view);
                answer(what, window, cx);
            })
            .focus(focus)
            .into_any_element()
        };
        let [copy, move_, cancel] = self.focus.clone();
        let actions = vec![
            button("drop-copy", "Copy", Drop::Copy, &copy, cx),
            button("drop-move", "Move", Drop::Move, &move_, cx),
            button("drop-cancel", "Cancel", Drop::Cancel, &cancel, cx),
        ];
        let header = AppDialogSpec { title: self.title.clone(), icon: IconName::SwapHoriz, danger: false, width: 520.0 };
        let (answer, view): (Answer, AnyView) = (self.answer.clone(), cx.entity().into());
        let handles = self.focus.clone();
        dialog_layer(app_dialog(header, content, actions, None, cx).on_key_down(move |e: &KeyDownEvent, window, cx| {
            if e.is_held || e.keystroke.modifiers.modified() {
                return;
            }
            let key = e.keystroke.key.as_str();
            let by_letter = match key {
                "c" => Some(Drop::Copy),
                "m" => Some(Drop::Move),
                "q" | "escape" => Some(Drop::Cancel),
                _ => None,
            };
            if let Some(what) = by_letter {
                cx.stop_propagation();
                close_modal_view(window, cx, &view);
                answer(what, window, cx);
            } else if matches!(key, "left" | "right" | "tab") {
                let at = handles.iter().position(|h| h.is_focused(window)).unwrap_or(0) as i32;
                let step = if key == "left" { -1 } else { 1 };
                window.focus(&handles[(at + step).rem_euclid(3) as usize], cx);
                cx.stop_propagation();
            }
        }))
    }
}

/// Asks whether to copy or move; `on_result` is told once, after the dialog
/// has closed.
fn ask_drop(
    window: &mut Window,
    cx: &mut App,
    title: String,
    message: String,
    target: String,
    on_result: impl Fn(Drop, &mut Window, &mut App) + 'static,
) {
    let told = Cell::new(false);
    let answer: Answer = Rc::new(move |what, window, cx| {
        if !told.replace(true) {
            on_result(what, window, cx);
        }
    });
    let focus = [cx.focus_handle().tab_stop(true), cx.focus_handle().tab_stop(true), cx.focus_handle().tab_stop(true)];
    let first = focus[0].clone();
    let dismissed = answer.clone();
    let view: AnyView = cx.new(|_| DropDialog { title: title.into(), message: message.into(), target: target.into(), focus, answer }).into();
    let options = ModalOptions { on_dismiss: Some(Rc::new(move |window, cx| dismissed(Drop::Cancel, window, cx))), ..Default::default() };
    open_modal_with(window, cx, view, first, options);
}

impl ExplorerPage {
    /// The rows being dragged from the row `index` of `side`: all the marked
    /// rows when it is one of them, else it alone. `None` for `..`.
    pub(super) fn drag_of(&self, side: Side, entry: &FileEntry) -> Option<FileDrag> {
        if entry.is_parent() {
            return None;
        }
        let pane = self.tab().pane(side);
        let items = if pane.state.is_selected(entry) {
            pane.state.shown().iter().filter(|e| !e.is_parent() && pane.state.is_selected(e)).cloned().collect()
        } else {
            vec![entry.clone()]
        };
        Some(FileDrag { side, src: pane.target.clone(), src_dir: pane.path.clone(), items })
    }

    /// `_handleDropOnTarget`: the rows were dropped on the folder `dir` of
    /// the pane `dest`, called `folder` in the questions.
    pub(super) fn dropped(&mut self, drag: &FileDrag, dest: Side, dir: String, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        if drag.items.is_empty() {
            return;
        }
        let tab = self.tab();
        let to = tab.pane(dest);
        let request = |is_move: bool| TransferRequest {
            items: drag.items.clone(),
            src: drag.src.clone(),
            src_dir: drag.src_dir.clone(),
            dst: to.target.clone(),
            dst_dir: dir.clone(),
            is_move,
            owner: Some(tab.id),
        };
        let count = drag.items.len();
        let first = drag.items[0].name.clone();
        let this = cx.entity().downgrade();
        if drag.side == dest {
            // Into a folder of the same pane: a move.
            let question = if count > 1 {
                format!("Are you sure you want to move {count} items into '{folder}'?")
            } else {
                format!("Are you sure you want to move '{first}' into '{folder}'?")
            };
            let spec = ConfirmSpec::new(display_title("MOVE TO FOLDER"), question)
                .detail(format!("Destination: {dir}"))
                .confirm_label("Move")
                .letters();
            let request = request(true);
            window.defer(cx, move |window, cx| {
                app_confirm(window, cx, spec, move |ok, _, cx| {
                    if ok {
                        let _ = this.update(cx, |this, cx| this.start_transfer(request.clone(), cx));
                    }
                });
            });
            return;
        }
        let label = to.target.label().to_string();
        let message = if count > 1 {
            format!("Transfer {count} items to {label} ({folder})?")
        } else {
            format!("Transfer '{first}' to {label} ({folder})?")
        };
        let (copy, moving) = (request(false), request(true));
        let title = display_title("DRAG & DROP TRANSFER").to_string();
        let target = format!("Target: {dir}");
        window.defer(cx, move |window, cx| {
            ask_drop(window, cx, title, message, target, move |what, _, cx| {
                let request = match what {
                    Drop::Copy => copy.clone(),
                    Drop::Move => moving.clone(),
                    Drop::Cancel => return,
                };
                let _ = this.update(cx, |this, cx| this.start_transfer(request, cx));
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, is_dir: bool) -> FileEntry {
        let name = path.rsplit(['/', '\\']).next().unwrap().to_string();
        FileEntry { name, path: path.into(), is_dir, size: 0, modified: None, modified_text: None }
    }

    fn drag(dir: &str, items: Vec<FileEntry>) -> FileDrag {
        FileDrag { side: Side::Left, src: NodeTarget::Local, src_dir: dir.into(), items }
    }

    #[test]
    fn rows_do_not_drop_where_they_are_nor_into_themselves() {
        let node = NodeTarget::Local;
        let sep = std::path::MAIN_SEPARATOR;
        let (root, a, b) = (format!("{sep}r"), format!("{sep}r{sep}a"), format!("{sep}r{sep}b"));
        let rows = drag(&root, vec![entry(&a, true), entry(&format!("{root}{sep}f.txt"), false)]);
        // Where they already are.
        assert!(!can_drop_into(&rows, &node, &root));
        // Into one of the rows dragged, or a folder inside it.
        assert!(!can_drop_into(&rows, &node, &a));
        assert!(!can_drop_into(&rows, &node, &format!("{a}{sep}deep")));
        // Another folder, or a folder whose name only starts the same.
        assert!(can_drop_into(&rows, &node, &b));
        assert!(can_drop_into(&rows, &node, &format!("{a}x")));
        // The same folder name on another node is another folder.
        assert!(can_drop_into(&drag("/r", vec![entry("/r/f", false)]), &NodeTarget::custom("h", None, "u", "p", std::path::Path::new("/")), "/r"));
    }
}
