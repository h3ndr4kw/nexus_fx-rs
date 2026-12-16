//! Opening a file (`_openViewFile`, `_openWithDefaultApp`, `_openInEditor`,
//! `_openRemoteFolder`, `FileExplorerOpenWithDialog` and the notices of
//! `file_explorer_view.dart`, commit eec7d17). A file of a node is brought
//! to this computer first. Programs are started through the page's
//! `Launcher`, never through a shell.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    Render, Styled, Window, div, px,
};
use nexus_core::files::external::{Editor, Kind, is_runnable, kind_of, remote_folder_args};
use nexus_core::files::{FileEntry, FilesError, NodeTarget};

use crate::assets::IconName;
use crate::explorer::dialogs::display_title;
use crate::explorer::model::Side;
use crate::explorer::ops::leaf;
use crate::explorer::page::{ExplorerPage, Tone};
use crate::theme::Theme;
use crate::widgets::app_dialog::{AppDialogSpec, ConfirmSpec, app_button, app_confirm, dialog_layer, dialog_shell};
use crate::widgets::dialog::{ModalOptions, close_modal_view, open_modal_with};

/// A message that is told and answered with OK (`FileExplorerNotificationDialog`).
pub(crate) struct NoticeDialog {
    title: gpui::SharedString,
    message: gpui::SharedString,
    detail: Option<gpui::SharedString>,
    icon: IconName,
    danger: bool,
    focus: FocusHandle,
}

impl Render for NoticeDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let content = div()
            .flex()
            .flex_col()
            .child(div().font_weight(FontWeight::MEDIUM).child(self.message.clone()))
            .children(self.detail.clone().map(|detail| div().mt(px(6.0)).text_size(px(12.0)).text_color(p.text.hsla()).child(detail)));
        let view: AnyView = cx.entity().into();
        let by_key = view.clone();
        let ok = app_button("notice-ok", "OK", move |window, cx| close_modal_view(window, cx, &view)).primary().focus(&self.focus);
        let header = AppDialogSpec { title: self.title.clone(), icon: self.icon, danger: self.danger, width: 460.0 };
        let body = div().pt(px(16.0)).px(px(20.0)).pb(px(18.0)).text_size(px(13.0)).text_color(p.primary_text().hsla()).child(content);
        dialog_layer(dialog_shell(header, body, vec![ok.into_any_element()], None, cx).on_key_down(move |e: &KeyDownEvent, window, cx| {
            if !e.is_held && matches!(e.keystroke.key.as_str(), "escape" | "q" | "enter") && !e.keystroke.modifiers.modified() {
                cx.stop_propagation();
                close_modal_view(window, cx, &by_key);
            }
        }))
    }
}

/// Tells `message` (and `detail` below it) with the title `title`.
pub(super) fn open_notice(window: &mut Window, cx: &mut App, title: &str, message: String, detail: Option<String>, icon: IconName, danger: bool) {
    let focus = cx.focus_handle().tab_stop(true);
    let first = focus.clone();
    let view: AnyView = cx
        .new(|_| NoticeDialog { title: display_title(title).into(), message: message.into(), detail: detail.map(Into::into), icon, danger, focus })
        .into();
    open_modal_with(window, cx, view, first, ModalOptions::default());
}

type Choice = Rc<dyn Fn(Option<Editor>, &mut Window, &mut App)>;

/// `FileExplorerOpenWithDialog`: the editor for a `.log` or `.txt`. `1` to
/// `5`, `j`/`k` and the arrows, `Enter` and `Esc`/`q` work without the mouse.
pub(crate) struct OpenWithDialog {
    name: gpui::SharedString,
    selected: usize,
    default: Editor,
    focus: FocusHandle,
    choose: Choice,
}

impl OpenWithDialog {
    fn pick(&mut self, editor: Option<Editor>, window: &mut Window, cx: &mut Context<Self>) {
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
        (self.choose)(editor, window, cx);
    }
}

fn editor_icon(editor: Editor) -> IconName {
    match editor {
        Editor::NotepadPlusPlus => IconName::EditNote,
        Editor::Nvim => IconName::Terminal,
        Editor::VsCode => IconName::CodeRounded,
        Editor::Zed => IconName::Bolt,
        Editor::Builtin => IconName::Visibility,
    }
}

impl Render for OpenWithDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let head = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(16.0))
            .py(px(12.0))
            .child(gpui::svg().path(IconName::InsertDriveFileOutlined.path()).size(px(14.0)).text_color(p.text.hsla()))
            .child(div().flex_1().overflow_hidden().text_size(px(12.5)).text_color(p.primary_text().hsla()).child(self.name.clone()));
        let mut list = div().flex().flex_col().child(head).child(div().h(px(1.0)).w_full().bg(p.border_subtle().hsla()));
        for (index, editor) in Editor::ALL.into_iter().enumerate() {
            let selected = index == self.selected;
            let mut row = div()
                .id(("open-with", index))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .h(px(36.0))
                .px(px(16.0))
                .cursor_pointer()
                .child(gpui::svg().path(editor_icon(editor).path()).size(px(16.0)).text_color(p.text.hsla()))
                .child(div().flex_1().text_size(px(13.0)).text_color(p.primary_text().hsla()).child(format!("{}. {}", index + 1, editor.label())))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| this.pick(Some(editor), window, cx)));
            if selected {
                row = row.bg(p.primary.with_alpha(0.15).hsla());
            }
            if editor == self.default {
                row = row.child(
                    div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(p.primary.hsla())
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.primary.hsla())
                        .child("DEFAULT"),
                );
            }
            list = list.child(row);
        }
        let hint = div().text_size(px(11.0)).text_color(p.text.hsla()).child("\u{2191}/\u{2193} or j/k to move  \u{00b7}  1-5 to choose  \u{00b7}  Enter to open");
        let this = cx.entity();
        let cancel = app_button("open-with-cancel", "Cancel", move |window, cx| {
            this.update(cx, |this, cx| this.pick(None, window, cx));
        });
        let header = AppDialogSpec { title: display_title("OPEN WITH").into(), icon: IconName::OpenInNew, danger: false, width: 520.0 };
        dialog_layer(
            dialog_shell(header, list, vec![cancel.into_any_element()], Some(hint.into_any_element()), cx)
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                    if e.is_held || e.keystroke.modifiers.modified() {
                        return;
                    }
                    let n = Editor::ALL.len();
                    match e.keystroke.key.as_str() {
                        "down" | "j" => this.selected = (this.selected + 1) % n,
                        "up" | "k" => this.selected = (this.selected + n - 1) % n,
                        "enter" => return this.pick(Some(Editor::ALL[this.selected]), window, cx),
                        "escape" | "q" => return this.pick(None, window, cx),
                        key => match key.parse::<usize>() {
                            Ok(number) if (1..=n).contains(&number) => return this.pick(Some(Editor::ALL[number - 1]), window, cx),
                            _ => return,
                        },
                    }
                    cx.stop_propagation();
                    cx.notify();
                })),
        )
    }
}

/// Asks which editor; `on_result` is told once, after the dialog has closed
/// (`None` for Cancel).
fn ask_editor(window: &mut Window, cx: &mut App, name: String, default: Editor, on_result: impl Fn(Option<Editor>, &mut Window, &mut App) + 'static) {
    let told = Cell::new(false);
    let choose: Choice = Rc::new(move |editor, window, cx| {
        if !told.replace(true) {
            on_result(editor, window, cx);
        }
    });
    let focus = cx.focus_handle().tab_stop(true);
    let first = focus.clone();
    let dismissed = choose.clone();
    let selected = Editor::ALL.iter().position(|e| *e == default).unwrap_or(0);
    let view: AnyView = cx.new(|_| OpenWithDialog { name: name.into(), selected, default, focus, choose }).into();
    let options = ModalOptions { on_dismiss: Some(Rc::new(move |window, cx| dismissed(None, window, cx))), ..Default::default() };
    open_modal_with(window, cx, view, first, options);
}

impl ExplorerPage {
    /// The file `entry` of the pane `side`, as Enter opens it.
    pub(super) fn open_file(&mut self, side: Side, entry: FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.tab().pane(side).target.clone();
        let name = leaf(&entry.path, target.is_local()).to_string();
        match kind_of(&name) {
            Kind::DefaultApp => self.open_default(target, entry, name, window, cx),
            Kind::Text => self.ask_open_with(target, entry, name, window, cx),
            Kind::Pcap => self.open_pcap(target, entry, name, window, cx),
            Kind::Other => self.open_in_viewer(target, entry, name, window, cx),
        }
    }

    /// The file `entry` as a path of this computer: its own, or a copy of
    /// what a node has. `saying` is the status while the copy is made.
    #[allow(clippy::too_many_arguments)]
    fn with_copy(
        &mut self,
        target: NodeTarget,
        entry: &FileEntry,
        name: String,
        saying: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<PathBuf, FilesError>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if target.is_local() {
            return then(self, Ok(PathBuf::from(&entry.path)), window, cx);
        }
        self.set_status(saying, Tone::Info, cx);
        let (workspace, path) = (self.workspace.clone(), entry.path.clone());
        cx.spawn_in(window, async move |this, cx| {
            let result = workspace.download_copy(&target, &path, &name).await;
            let _ = this.update_in(cx, |this, window, cx| then(this, result, window, cx));
        })
        .detach();
    }

    fn open_default(&mut self, target: NodeTarget, entry: FileEntry, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if !target.is_local() && is_runnable(&name) {
            let host = target.label().to_string();
            let spec = ConfirmSpec::new(display_title("RUN DOWNLOADED FILE"), format!("Run this file downloaded from {host}?"))
                .detail(format!("'{name}' came from {host}. Opening it runs it on this computer."))
                .confirm_label("Run")
                .danger()
                .icon(IconName::WarningAmberRounded);
            let this = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                app_confirm(window, cx, spec, move |ok, window, cx| {
                    if ok {
                        let (target, entry, name) = (target.clone(), entry.clone(), name.clone());
                        let _ = this.update(cx, |this, cx| this.fetch_and_open_default(target, entry, name, window, cx));
                    }
                });
            });
            return;
        }
        self.fetch_and_open_default(target, entry, name, window, cx);
    }

    fn fetch_and_open_default(&mut self, target: NodeTarget, entry: FileEntry, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let saying = format!("Downloading '{name}'...");
        let shown = name.clone();
        self.with_copy(target, &entry, name, saying, window, cx, move |this, copy, _, cx| match copy {
            Ok(path) => {
                let launcher = this.launcher.clone();
                cx.spawn(async move |this, cx| {
                    let launched = cx.background_spawn(async move { launcher.open_default(&path) }).await;
                    let _ = this.update(cx, |this, cx| {
                        if launched {
                            this.set_status(format!("Opening '{shown}' with the default application..."), Tone::Success, cx);
                        } else {
                            this.set_status(format!("No default application could open '{shown}'."), Tone::Error, cx);
                        }
                    });
                })
                .detach();
            }
            Err(error) => this.set_status(format!("Failed to download '{shown}': {error}"), Tone::Error, cx),
        });
    }

    fn ask_open_with(&mut self, target: NodeTarget, entry: FileEntry, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let shown = name.clone();
        window.defer(cx, move |window, cx| {
            ask_editor(window, cx, shown, Editor::NotepadPlusPlus, move |chosen, window, cx| {
                let Some(editor) = chosen else { return };
                let (target, entry, name) = (target.clone(), entry.clone(), name.clone());
                let _ = this.update(cx, |this, cx| {
                    if editor == Editor::Builtin {
                        this.open_in_viewer(target, entry, name, window, cx);
                    } else {
                        this.open_in_editor(target, vec![entry], editor, true, window, cx);
                    }
                });
            });
        });
    }

    /// `_openInEditor`: each of `items` in `editor`. A file of a node is a
    /// copy; a folder of a node is opened where it is. With `notices` the
    /// failures are also told in a dialog, as the Open With flow does.
    pub(super) fn open_in_editor(
        &mut self,
        target: NodeTarget,
        items: Vec<FileEntry>,
        editor: Editor,
        notices: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (workspace, launcher) = (self.workspace.clone(), self.launcher.clone());
        let label = editor.label();
        cx.spawn_in(window, async move |this, cx| {
            for item in items {
                let local = target.is_local();
                let name = leaf(&item.path, local).to_string();
                let path: PathBuf = if !local && item.is_dir {
                    let (target, name, path, launcher) = (target.clone(), name.clone(), item.path.clone(), launcher.clone());
                    let told = cx.background_spawn(async move { open_remote_folder(&*launcher, &target, editor, &path, &name) }).await;
                    let ok = this.update_in(cx, |this, _, cx| {
                        let (text, tone) = match told {
                            Ok(text) => (text, Tone::Success),
                            Err(text) => (text, Tone::Error),
                        };
                        this.set_status(text, tone, cx);
                        tone == Tone::Success
                    });
                    if !matches!(ok, Ok(true)) {
                        return;
                    }
                    continue;
                } else if local {
                    PathBuf::from(&item.path)
                } else {
                    let saying = format!("Downloading '{name}' for preview in {label}...");
                    let _ = this.update(cx, |this, cx| this.set_status(saying, Tone::Info, cx));
                    match workspace.download_copy(&target, &item.path, &name).await {
                        Ok(path) => path,
                        Err(error) => {
                            let _ = this.update_in(cx, |this, window, cx| {
                                this.set_status(format!("Failed to download '{name}': {error}"), Tone::Error, cx);
                                if notices {
                                    let (message, detail) = (format!("Failed to download remote file '{name}'."), error.to_string());
                                    open_notice(window, cx, "DOWNLOAD FAILED", message, Some(detail), IconName::ErrorOutline, true);
                                }
                            });
                            return;
                        }
                    }
                };
                let started = {
                    let launcher = launcher.clone();
                    cx.background_spawn(async move { launcher.launch_editor(editor, &path) }).await
                };
                let stop = this
                    .update_in(cx, |this, window, cx| {
                        if started {
                            this.set_status(format!("Opening '{name}' in {label}..."), Tone::Success, cx);
                            return false;
                        }
                        this.set_status(format!("{label} is not installed or failed to launch."), Tone::Error, cx);
                        if notices {
                            let message = format!("{label} is not installed or executable not found on this system.");
                            let detail = format!("Unable to open '{name}'. Please make sure {label} is installed and available in your PATH.");
                            open_notice(window, cx, "EDITOR NOT FOUND", message, Some(detail), IconName::WarningAmberRounded, true);
                        }
                        true
                    })
                    .unwrap_or(true);
                if stop {
                    return;
                }
            }
        })
        .detach();
    }

    fn open_pcap(&mut self, target: NodeTarget, entry: FileEntry, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if !target.is_local() {
            self.set_status(format!("Remote pcap '{name}' must be copied to local filesystem to open in Wireshark."), Tone::Error, cx);
            let message = format!("Cannot open remote pcap '{name}' directly in Wireshark GUI.");
            let detail = "Please copy/transfer this file to the Local Filesystem first, then open it in Wireshark.".to_string();
            window.defer(cx, move |window, cx| {
                open_notice(window, cx, "REMOTE PCAP FILE", message, Some(detail), IconName::InfoOutline, false);
            });
            return;
        }
        let (launcher, path) = (self.launcher.clone(), PathBuf::from(&entry.path));
        cx.spawn_in(window, async move |this, cx| {
            let found = {
                let launcher = launcher.clone();
                cx.background_spawn(async move { launcher.wireshark_path().is_some() }).await
            };
            let launched = found && cx.background_spawn(async move { launcher.launch_wireshark(&path) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if launched {
                    this.set_status(format!("Opening '{name}' in Wireshark GUI..."), Tone::Success, cx);
                } else if found {
                    this.set_status(format!("Failed to start Wireshark for '{name}'."), Tone::Error, cx);
                    let message = format!("Failed to launch Wireshark GUI for '{name}'.");
                    let detail = "Please check system permissions or try opening Wireshark manually.".to_string();
                    open_notice(window, cx, "LAUNCH FAILED", message, Some(detail), IconName::ErrorOutline, true);
                } else {
                    this.set_status(format!("Wireshark is not installed. Unable to open '{name}'."), Tone::Error, cx);
                    let message = "Wireshark GUI is not installed on this system.".to_string();
                    let detail = format!(
                        "Cannot open '{name}'.\nPlease install Wireshark from https://www.wireshark.org or make sure Wireshark.exe is in your PATH."
                    );
                    open_notice(window, cx, "WIRESHARK NOT FOUND", message, Some(detail), IconName::WarningAmberRounded, true);
                }
            });
        })
        .detach();
    }

    /// `Open With Code` and `Open With Zed`, for the editors found installed.
    pub(super) fn editor_items(&self, cx: &mut Context<Self>, side: Side, items: Vec<FileEntry>) -> Vec<crate::widgets::menu::MenuItem> {
        let target = self.tab().pane(side).target.clone();
        [(Editor::VsCode, "Open With Code", IconName::CodeRounded), (Editor::Zed, "Open With Zed", IconName::Bolt)]
            .into_iter()
            .filter(|(editor, _, _)| self.editor_installed(*editor))
            .map(|(editor, label, icon)| {
                let (target, items) = (target.clone(), items.clone());
                self.menu_item(cx, label, Some(icon), None, true, move |this, window, cx| {
                    this.open_in_editor(target.clone(), items.clone(), editor, false, window, cx)
                })
            })
            .collect()
    }

    /// Whether the menu offers `editor`: found installed. Until the search at
    /// the page's first showing has ended, none is.
    pub(super) fn editor_installed(&self, editor: Editor) -> bool {
        self.editors.get(&editor).copied().unwrap_or(false)
    }

    /// Looks for the editors the menus offer, off the UI thread.
    pub(super) fn probe_editors(&mut self, cx: &mut Context<Self>) {
        let launcher = self.launcher.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { [Editor::VsCode, Editor::Zed].map(|editor| (editor, launcher.is_installed(editor))) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.editors.extend(found);
                cx.notify();
            });
        })
        .detach();
    }
}

/// `_openRemoteFolder`: what to say after starting `editor` on the folder
/// `path` of a node, or why it did not start.
fn open_remote_folder(launcher: &dyn nexus_core::files::external::Launcher, target: &NodeTarget, editor: Editor, path: &str, name: &str) -> Result<String, String> {
    let Some(endpoint) = target.endpoint() else { return Err(format!("{} cannot open this host or user name.", editor.label())) };
    let Some(args) = remote_folder_args(editor, &endpoint.host, endpoint.port, &endpoint.username, path) else {
        return Err(format!("{} cannot open this host or user name.", editor.label()));
    };
    if !launcher.launch_args(editor, &args) {
        return Err(format!("{} failed to launch.", editor.label()));
    }
    let jump = if target.has_jump() { " The jump host must be set in ~/.ssh/config." } else { "" };
    Ok(format!("Opening '{name}' on {} in {}...{jump}", endpoint.host, editor.label()))
}
