//! `SnippetPickerModal` and `SnippetEditorDialog` (`snippet_dialogs.dart`).

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext, ClickEvent, Context, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{InputEvent, InputState, Textarea, TextareaState};
use nexus_core::snippets::{Snippet, Snippets};

use crate::assets::IconName;
use crate::theme::Theme;
use crate::widgets::app_dialog::{AppDialogSpec, ConfirmSpec, app_button, app_confirm, app_dialog, dialog_layer};
use crate::widgets::dialog::{close_modal_view, open_modal};
use crate::widgets::field::text_field;
use crate::widgets::fuzzy::fuzzy_match;

const MONO: &str = crate::theme::MONO;

/// `searchSnippets`: the name counts most, then the description, then a command.
pub fn search<'a>(items: &'a [Snippet], query: &str) -> Vec<&'a Snippet> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return items.iter().collect();
    }
    let score = |text: &str| fuzzy_match(&query, text).map(|m| m.score);
    let mut found: Vec<(i32, &Snippet)> = items
        .iter()
        .filter_map(|s| {
            let mut best = score(&s.name).map_or(0, |n| n + 200);
            if let Some(n) = score(&s.description).filter(|n| *n > best) {
                best = n + 50;
            }
            best = s.commands.iter().filter_map(|c| score(c)).fold(best, i32::max);
            (best > 0).then_some((best, s))
        })
        .collect();
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    found.into_iter().map(|(_, s)| s).collect()
}

type OnPick = Rc<dyn Fn(String, &mut Window, &mut App)>;

pub struct SnippetPicker {
    pub(crate) store: Snippets,
    search: Entity<InputState>,
    cursor: usize,
    on_pick: OnPick,
    _changes: Subscription,
}

impl SnippetPicker {
    /// `on_pick` gets the script of the chosen snippet.
    pub fn open(window: &mut Window, cx: &mut App, path: PathBuf, on_pick: impl Fn(String, &mut Window, &mut App) + 'static) {
        let store = Snippets::load(path);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search snippet by name or command..."));
        let focus = search.read(cx).focus_handle(cx);
        let view = cx.new(|cx| {
            let changes = cx.subscribe_in(&search, window, |this: &mut SnippetPicker, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.choose(this.cursor, window, cx),
                InputEvent::Change => {
                    this.cursor = 0;
                    cx.notify();
                }
                _ => {}
            });
            SnippetPicker { store, search, cursor: 0, on_pick: Rc::new(on_pick), _changes: changes }
        });
        open_modal(window, cx, view, focus);
    }

    fn shown(&self, cx: &App) -> Vec<Snippet> {
        search(self.store.items(), &self.search.read(cx).value()).into_iter().cloned().collect()
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snippet) = self.shown(cx).into_iter().nth(index) else { return };
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
        (self.on_pick)(snippet.script(), window, cx);
    }

    fn edit(&mut self, snippet: Option<Snippet>, window: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.entity();
        window.defer(cx, move |window, cx| SnippetEditor::open(window, cx, picker, snippet));
    }
}

impl Render for SnippetPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let shown = self.shown(cx);
        let empty = shown.is_empty().then(|| {
            let query = self.search.read(cx).value();
            if let Some(why) = self.store.broken() {
                format!("The snippets file cannot be read, and is left as it is. {why}")
            } else if query.is_empty() {
                "No snippets saved yet.".to_string()
            } else {
                format!("No snippets matching \"{query}\"")
            }
        });
        let rows: Vec<AnyElement> = shown
            .into_iter()
            .enumerate()
            .map(|(i, snippet)| {
                let lines = snippet.line_count();
                let count = if lines > 1 { format!("{lines} lines") } else { "1 cmd".to_string() };
                let preview: Vec<&str> = snippet.commands.iter().map(String::as_str).take(2).collect();
                let preview = preview.join("\n");
                let edited = snippet.clone();
                div()
                    .id(("snippet", i))
                    .debug_selector(move || format!("snippet-{i}"))
                    .px(px(8.0))
                    .py(px(6.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .when(i == self.cursor, |d| d.bg(p.primary.with_alpha(0.15).hsla()))
                    .hover(|s| s.bg(p.primary.with_alpha(0.1).hsla()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.choose(i, window, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(8.0))
                                    .child(div().truncate().text_size(px(12.5)).child(SharedString::from(snippet.name.clone())))
                                    .child(div().font_family(MONO).text_size(px(9.5)).text_color(p.primary.hsla()).child(count)),
                            )
                            .when(!snippet.description.is_empty(), |d| {
                                d.child(div().truncate().text_size(px(11.0)).text_color(p.dim_text(0.6).hsla()).child(SharedString::from(snippet.description.clone())))
                            })
                            .child(div().font_family(MONO).text_size(px(11.0)).line_clamp(2).child(SharedString::from(preview))),
                    )
                    .child(
                        div()
                            .id(("snippet-edit", i))
                            .debug_selector(move || format!("snippet-edit-{i}"))
                            .flex_shrink_0()
                            .p(px(4.0))
                            .rounded(px(4.0))
                            .hover(|s| s.bg(p.primary.with_alpha(0.2).hsla()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.edit(Some(edited.clone()), window, cx);
                            }))
                            .child(svg().path(IconName::EditOutlined.path()).size(px(14.0)).text_color(p.dim_text(0.8).hsla())),
                    )
                    .into_any_element()
            })
            .collect();
        let body = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(text_field(&self.search).dialog_style().padding(10.0, 8.0).text_size(13.0))
            .child(div().id("snippet-list").max_h(px(340.0)).overflow_y_scroll().flex().flex_col().children(rows))
            .when_some(empty, |d, text| d.child(div().py(px(16.0)).text_size(px(12.0)).text_color(p.dim_text(0.7).hsla()).child(text)))
            .child(div().text_size(px(11.0)).text_color(p.dim_text(0.6).hsla()).child("Click snippet to insert into command line"));
        let this = cx.entity();
        let new = app_button("snippet-new", "New Snippet", move |window, cx| this.update(cx, |d, cx| d.edit(None, window, cx))).primary();
        let header = AppDialogSpec { title: "Snippets".into(), icon: IconName::Terminal, danger: false, width: 620.0 };
        dialog_layer(app_dialog(header, body, vec![new.into_any_element()], None, cx)).capture_key_down(cx.listener(
            |this, e: &KeyDownEvent, _, cx| {
                let last = this.shown(cx).len().saturating_sub(1);
                match e.keystroke.key.as_str() {
                    "down" => this.cursor = (this.cursor + 1).min(last),
                    "up" => this.cursor = this.cursor.saturating_sub(1),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            },
        ))
    }
}

pub struct SnippetEditor {
    picker: Entity<SnippetPicker>,
    /// `None` for a new one.
    id: Option<String>,
    original: String,
    name: Entity<InputState>,
    description: Entity<InputState>,
    commands: Entity<TextareaState>,
    error: Option<String>,
}

impl SnippetEditor {
    fn open(window: &mut Window, cx: &mut App, picker: Entity<SnippetPicker>, snippet: Option<Snippet>) {
        let s = snippet.clone().unwrap_or_default();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(s.name.clone()).placeholder("e.g. Restart Web Server & Check Status"));
        let description =
            cx.new(|cx| InputState::new(window, cx).default_value(s.description.clone()).placeholder("Brief explanation of this snippet"));
        let script = s.script();
        let commands = cx.new(|cx| {
            TextareaState::new(window, cx).auto_grow(6, 12).default_value(script).placeholder("systemctl stop myapp\ngit pull origin main")
        });
        let focus = name.read(cx).focus_handle(cx);
        let view = cx.new(|_| SnippetEditor {
            picker,
            id: snippet.as_ref().map(|s| s.id.clone()),
            original: s.name,
            name,
            description,
            commands,
            error: None,
        });
        open_modal(window, cx, view, focus);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().to_string();
        let script = self.commands.read(cx).value().to_string();
        let description = self.description.read(cx).value().to_string();
        let problem = if name.trim().is_empty() {
            Some("Snippet name is required".to_string())
        } else if script.trim().is_empty() {
            Some("At least one command is required".to_string())
        } else {
            let id = self.id.clone();
            self.picker.update(cx, |p, cx| {
                cx.notify();
                p.store.save(id.as_deref(), &name, &description, &script).err().map(|e| format!("Could not save the snippet: {e}"))
            })
        };
        match problem {
            Some(problem) => {
                self.error = Some(problem);
                cx.notify();
            }
            None => self.close(window, cx),
        }
    }

    fn ask_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone() else { return };
        let spec = ConfirmSpec::new("Delete Snippet?", format!("Are you sure you want to delete \"{}\"?", self.original))
            .confirm_label("Delete")
            .icon(IconName::DeleteOutline)
            .danger();
        let this = cx.entity();
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, spec, move |delete, window, cx| {
                if !delete {
                    return;
                }
                this.update(cx, |editor, cx| {
                    let failed = editor.picker.update(cx, |p, cx| {
                        cx.notify();
                        p.store.delete(&id).err()
                    });
                    match failed {
                        Some(e) => {
                            editor.error = Some(format!("Could not delete the snippet: {e}"));
                            cx.notify();
                        }
                        None => editor.close(window, cx),
                    }
                });
            });
        });
    }
}

impl Render for SnippetEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let label = |text: &'static str| div().mt(px(8.0)).mb(px(4.0)).text_size(px(11.5)).text_color(p.dim_text(0.8).hsla()).child(text);
        let body = div()
            .flex()
            .flex_col()
            .child(label("Snippet Name"))
            .child(text_field(&self.name).dialog_style().padding(10.0, 8.0).text_size(13.0))
            .child(label("Description (optional)"))
            .child(text_field(&self.description).dialog_style().padding(10.0, 8.0).text_size(13.0))
            .child(label("Commands (one per line)"))
            .child(
                div()
                    .border_1()
                    .border_color(p.input_border.hsla())
                    .rounded(px(4.0))
                    .px(px(6.0))
                    .font_family(MONO)
                    .text_size(px(12.0))
                    .child(Textarea::new(&self.commands).appearance(false).bordered(false)),
            )
            .when_some(self.error.clone(), |d, error| d.child(div().mt(px(8.0)).text_size(px(12.0)).text_color(p.error.hsla()).child(error)));
        let this = cx.entity();
        let save_label = if self.id.is_some() { "Update Snippet" } else { "Save Snippet" };
        let save = app_button("snippet-save", save_label, move |window, cx| this.update(cx, |d, cx| d.save(window, cx))).primary();
        let view: AnyView = cx.entity().into();
        let cancel = app_button("snippet-cancel", "Cancel", move |window, cx| close_modal_view(window, cx, &view));
        let delete = self.id.is_some().then(|| {
            let this = cx.entity();
            app_button("snippet-delete", "Delete", move |window, cx| this.update(cx, |d, cx| d.ask_delete(window, cx))).danger().into_any_element()
        });
        let title = if self.id.is_some() { "Edit Snippet" } else { "New Command Snippet" };
        let header = AppDialogSpec { title: title.into(), icon: IconName::Terminal, danger: false, width: 580.0 };
        dialog_layer(app_dialog(header, body, vec![cancel.into_any_element(), save.into_any_element()], delete, cx))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use crate::nexus::view::NexusView;
    use crate::shell::root::Root;
    use crate::shell::root::test_support::{modal_count, press_and_release, root_window, top_modal};

    use super::*;

    const LOCAL: &str = "sess_local_default";

    fn pane(cx: &mut TestAppContext) -> (Entity<Root>, Entity<NexusView>, PathBuf, &mut VisualTestContext) {
        let (root, cx) = root_window(cx);
        cx.executor().allow_parking();
        let view = root.read_with(cx, |r, _| r.nexus().clone());
        view.update(cx, |v, cx| v.open_profile(LOCAL, cx)).expect("a local shell opens");
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-shift-space");
        cx.run_until_parked();
        let path = view.read_with(cx, |v, _| v.workspace().paths().snippets_file());
        (root, view, path, cx)
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    #[test]
    fn the_name_counts_more_than_a_command() {
        let s = |name: &str, command: &str| Snippet { name: name.into(), commands: vec![command.into()], ..Default::default() };
        let items = vec![s("other", "nginx -t"), s("nginx", "ls"), s("zzz", "pwd")];
        assert_eq!(search(&items, "nginx").iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["nginx", "other"]);
        assert_eq!(search(&items, "  ").len(), 3);
    }

    #[gpui::test]
    fn ctrl_k_picks_a_snippet_into_the_box_and_sends_nothing(cx: &mut TestAppContext) {
        let (root, view, _, cx) = pane(cx);
        cx.simulate_keystrokes("ctrl-k");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        cx.simulate_input("System Health");
        cx.run_until_parked();
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 0);
        assert_eq!(view.read_with(cx, |v, cx| v.command_text(cx)), "uptime\nfree -h\ndf -h");
        assert!(view.read_with(cx, |v, _| v.history.entries().is_empty()));
        view.update(cx, |v, cx| v.close_all(cx));
    }

    #[gpui::test]
    fn a_new_snippet_needs_a_name_and_is_saved_and_can_be_deleted(cx: &mut TestAppContext) {
        let (root, view, path, cx) = pane(cx);
        click("command-snippets", cx);
        click("snippet-new", cx);
        assert_eq!(modal_count(&root, cx), 2);
        click("snippet-save", cx);
        assert_eq!(modal_count(&root, cx), 2, "nothing to save yet");
        let editor = top_modal::<SnippetEditor>(&root, cx).expect("the editor");
        cx.update(|window, cx| {
            editor.update(cx, |e, cx| {
                e.name.update(cx, |s, cx| s.set_value("mine", window, cx));
                e.commands.update(cx, |s, cx| s.set_value("uname -a", window, cx));
            })
        });
        click("snippet-save", cx);
        assert_eq!(modal_count(&root, cx), 1);
        assert_eq!(Snippets::load(path.clone()).items()[0].name, "mine");
        click("snippet-edit-0", cx);
        click("snippet-delete", cx);
        click("confirm-ok", cx);
        assert_eq!(modal_count(&root, cx), 1);
        assert_eq!(Snippets::load(path).items().len(), 5);
        view.update(cx, |v, cx| v.close_all(cx));
    }

    fn picker(cx: &mut TestAppContext) -> (Entity<Root>, PathBuf, &mut VisualTestContext) {
        let (root, cx) = root_window(cx);
        let path = root.read_with(cx, |r, _| r.workspace().paths().snippets_file());
        let file = path.clone();
        cx.update(|window, cx| SnippetPicker::open(window, cx, file, |_, _, _| {}));
        cx.run_until_parked();
        (root, path, cx)
    }

    /// Also over the box of commands, where Tab would indent.
    #[gpui::test]
    fn a_snippet_is_written_with_the_keyboard_alone(cx: &mut TestAppContext) {
        let (root, path, cx) = picker(cx);
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 2, "New Snippet opened the editor");
        cx.simulate_input("mine");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("about");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("uname -a");
        cx.simulate_keystrokes("tab tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 1, "Save closed the editor");
        let saved = Snippets::load(path);
        let snippet = saved.items().iter().find(|s| s.name == "mine").expect("the snippet");
        assert_eq!((snippet.description.as_str(), snippet.script().as_str()), ("about", "uname -a"));
    }

    #[gpui::test]
    fn shift_tab_goes_round_the_snippet_editor(cx: &mut TestAppContext) {
        let (root, path, cx) = picker(cx);
        click("snippet-new", cx);
        cx.simulate_input("mine");
        // Name ← Save ← Cancel ← Commands.
        cx.simulate_keystrokes("shift-tab shift-tab shift-tab");
        cx.simulate_input("pwd");
        cx.simulate_keystrokes("tab tab");
        press_and_release(cx, "space");
        assert_eq!(modal_count(&root, cx), 1);
        assert!(Snippets::load(path).items().iter().any(|s| s.name == "mine" && s.script() == "pwd"));
    }
}
