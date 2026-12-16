//! The built-in viewer and editor of a text file (`FileExplorerViewFileDialog`
//! and the end of `_openViewFile`, commit eec7d17).
//!
//! Beyond Dart: only UTF-8 text up to 10 MiB is opened, a read that failed
//! never becomes text that can be saved over the file, a save is whole or not
//! at all and asks when the file has changed, and closing with unsaved text
//! asks first.

use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString,
    Styled, Subscription, WeakEntity, Window, div, px,
};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use nexus_core::files::text::{SaveError, fingerprint};
use nexus_core::files::{FileEntry, NodeTarget};
use nexus_core::workspace::Workspace;

use crate::assets::IconName;
use crate::explorer::dialogs::display_title;
use crate::explorer::open::open_notice;
use crate::explorer::page::{ExplorerPage, Tone};
use crate::explorer::view::MONO;
use crate::theme::Theme;
use crate::widgets::app_dialog::{AppDialogSpec, ConfirmSpec, app_button, app_confirm, dialog_layer, dialog_shell};
use crate::widgets::dialog::{ModalOptions, close_modal_view, open_modal_with};

/// The text as the area holds it, and whether the file uses CR LF: the area
/// holds LF only, so that a line typed is a line like the others; the file
/// gets its own line breaks back when it is saved.
pub(super) fn to_area(text: &str) -> (String, bool) {
    let crlf = text.contains("\r\n") && text.matches('\n').count() == text.matches("\r\n").count();
    if crlf { (text.replace("\r\n", "\n"), true) } else { (text.to_string(), false) }
}

/// What the file is to hold, for the text of the area.
pub(super) fn from_area(text: &str, crlf: bool) -> String {
    if crlf { text.replace('\n', "\r\n") } else { text.to_string() }
}

pub(crate) struct ViewerDialog {
    name: SharedString,
    path: String,
    target: NodeTarget,
    workspace: Workspace,
    page: WeakEntity<ExplorerPage>,
    area: Entity<TextareaState>,
    focus: FocusHandle,
    crlf: bool,
    /// What the file was when it was opened or last saved.
    fingerprint: u64,
    edited: bool,
    saving: bool,
    saved: bool,
    error: Option<SharedString>,
    _changes: Subscription,
}

impl ViewerDialog {
    fn text(&self, cx: &App) -> String {
        // Text pasted from Windows brings CR LF; the area holds LF only.
        from_area(&self.area.read(cx).value().replace("\r\n", "\n"), self.crlf)
    }

    /// Writes the text into the file. `force` writes over a file that has
    /// changed since it was opened.
    fn save(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let text = self.text(cx);
        self.saving = true;
        self.saved = false;
        self.error = None;
        cx.notify();
        let (workspace, target, path) = (self.workspace.clone(), self.target.clone(), self.path.clone());
        let was = (!force).then_some(self.fingerprint);
        cx.spawn_in(window, async move |this, cx| {
            let result = workspace.save_file_text(&target, &path, &text, was).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        this.fingerprint = fingerprint(text.as_bytes());
                        // Text typed while the save ran is not saved yet.
                        this.edited = this.text(cx) != text;
                        this.saved = !this.edited;
                        let name = this.name.clone();
                        let _ = this.page.update(cx, |page, cx| page.set_status(format!("Saved changes to '{name}'."), Tone::Success, cx));
                    }
                    Err(SaveError::Changed) => this.ask_overwrite(window, cx),
                    Err(SaveError::Failed(error)) => this.error = Some(format!("Save failed: {error}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_overwrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let spec = ConfirmSpec::new(display_title("FILE CHANGED"), format!("'{}' changed since it was opened. Overwrite it?", self.name))
            .detail("What was saved by someone or something else since then is lost.")
            .confirm_label("Overwrite")
            .danger();
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, spec, move |ok, window, cx| {
                if ok {
                    let _ = this.update(cx, |this, cx| this.save(true, window, cx));
                }
            });
        });
    }

    /// Esc: closes, after asking when there is text that was not saved.
    fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view: AnyView = cx.entity().into();
        if !self.edited {
            return close_modal_view(window, cx, &view);
        }
        let spec = ConfirmSpec::new(display_title("UNSAVED CHANGES"), format!("Discard changes to '{}'?", self.name))
            .confirm_label("Discard")
            .cancel_label("Keep editing")
            .danger();
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, spec, move |ok, window, cx| {
                if ok {
                    close_modal_view(window, cx, &view);
                }
            });
        });
    }

    #[cfg(test)]
    pub(crate) fn area_text(&self, cx: &App) -> String {
        self.area.read(cx).value().to_string()
    }

    #[cfg(test)]
    pub(crate) fn type_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.area.read(cx).value().to_string();
        self.area.update(cx, |state, cx| state.set_value(format!("{current}{text}"), window, cx));
        self.edited = true;
    }

    #[cfg(test)]
    pub(crate) fn save_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(false, window, cx);
    }

    #[cfg(test)]
    pub(crate) fn close_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request_close(window, cx);
    }
}

impl Render for ViewerDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let mut bar = div().flex().flex_row().items_center().gap(px(10.0)).px(px(16.0)).py(px(10.0));
        if self.saved && !self.edited {
            bar = bar.child(div().text_size(px(12.0)).text_color(p.success.hsla()).child("File saved successfully"));
        }
        let label = if self.saving { "Saving..." } else { "Save" };
        let this = cx.entity();
        let save = app_button("viewer-save", label, move |window, cx| {
            this.update(cx, |this, cx| this.save(false, window, cx));
        })
        .primary()
        .enabled(!self.saving);
        bar = bar.child(div().flex_1()).child(save);
        let mut body = div().flex().flex_col().h(px(540.0)).child(bar);
        if let Some(error) = self.error.clone() {
            body = body.child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .bg(p.error.with_alpha(0.14).hsla())
                    .child(gpui::svg().path(IconName::ErrorOutline.path()).size(px(16.0)).text_color(p.error.hsla()))
                    .child(div().flex_1().text_size(px(12.0)).text_color(p.error.hsla()).child(error)),
            );
        }
        body = body.child(
            div()
                .flex_1()
                .min_h_0()
                .p(px(12.0))
                .bg(p.surface_secondary().hsla())
                .font_family(MONO)
                .text_size(px(12.0))
                .child(Textarea::new(&self.area).appearance(false).bordered(false).h(gpui::relative(1.0))),
        );
        let header = AppDialogSpec { title: self.name.clone(), icon: IconName::DescriptionOutlined, danger: false, width: 860.0 };
        let _ = &self.focus;
        dialog_layer(dialog_shell(header, body, Vec::new(), None, cx).on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            let key = e.keystroke.key.as_str();
            let modifiers = e.keystroke.modifiers;
            if key == "escape" && !modifiers.modified() {
                cx.stop_propagation();
                if !e.is_held {
                    this.request_close(window, cx);
                }
            } else if key == "s" && modifiers.control && !modifiers.shift && !modifiers.alt {
                cx.stop_propagation();
                if !e.is_held {
                    this.save(false, window, cx);
                }
            }
        })))
    }
}

/// Opens the viewer on `text`, the text of the file `path` of `target`.
#[allow(clippy::too_many_arguments)]
pub(super) fn open_viewer(
    window: &mut Window,
    cx: &mut App,
    workspace: Workspace,
    page: WeakEntity<ExplorerPage>,
    target: NodeTarget,
    path: String,
    name: String,
    loaded: nexus_core::files::text::Loaded,
) {
    let (text, crlf) = to_area(&loaded.text);
    let area = cx.new(|cx| TextareaState::new(window, cx).default_value(text));
    let focus = area.read(cx).focus_handle(cx);
    let first = focus.clone();
    let fingerprint = loaded.fingerprint;
    let view = cx.new(|cx| {
        let changes = cx.subscribe_in(&area, window, |this: &mut ViewerDialog, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) && !this.edited {
                this.edited = true;
                this.saved = false;
                cx.notify();
            }
        });
        ViewerDialog {
            name: name.into(),
            path,
            target,
            workspace,
            page,
            area,
            focus,
            crlf,
            fingerprint,
            edited: false,
            saving: false,
            saved: false,
            error: None,
            _changes: changes,
        }
    });
    // Only Esc and the viewer's own controls close it: a click outside must not
    // lose what was typed.
    let options = ModalOptions { dismiss_on_barrier: false, ..Default::default() };
    open_modal_with(window, cx, view, first, options);
}

impl ExplorerPage {
    /// The file `entry` in the built-in viewer.
    pub(super) fn open_in_viewer(&mut self, target: NodeTarget, entry: FileEntry, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let (workspace, page) = (self.workspace.clone(), cx.entity().downgrade());
        let path = entry.path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let loaded = workspace.read_file_text(&target, &path, &name).await;
            let _ = this.update_in(cx, |this, window, cx| match loaded {
                Ok(loaded) => open_viewer(window, cx, workspace, page, target, path, name, loaded),
                Err(error) => {
                    this.set_status(error.to_string(), Tone::Error, cx);
                    open_notice(window, cx, "CANNOT OPEN FILE", error.to_string(), None, IconName::ErrorOutline, true);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_files_are_edited_with_lf_and_written_back_with_crlf() {
        let (area, crlf) = to_area("a\r\nb\r\n");
        assert_eq!((area.as_str(), crlf), ("a\nb\n", true));
        assert_eq!(from_area("a\nb\nc\n", true), "a\r\nb\r\nc\r\n");
    }

    #[test]
    fn mixed_or_lf_files_keep_their_line_breaks() {
        assert_eq!(to_area("a\nb\n"), ("a\nb\n".to_string(), false));
        assert_eq!(to_area("a\r\nb\n"), ("a\r\nb\n".to_string(), false));
        assert_eq!(to_area(""), (String::new(), false));
        assert_eq!(from_area("a\nb", false), "a\nb");
    }
}
