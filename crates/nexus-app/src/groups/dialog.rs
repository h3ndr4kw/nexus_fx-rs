//! The `New Session Group` / `Edit Group` dialog (design §6.1): a name, a search
//! box and a checklist of every session; ticks survive a new search.

use std::collections::HashSet;

use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState, SelectAll};
use nexus_core::groups::{Group, GroupOp, GroupsError, edit_ops, name_problem};
use nexus_core::workspace::Workspace;

use crate::assets::IconName;
use crate::groups::model::{DialogRow, dialog_rows, row_matches};
use crate::groups::picks::Picks;
use crate::groups::report;
use crate::groups::sidebar::open_new_members;
use crate::shell::root::Root;
use crate::theme::Theme;
use crate::widgets::app_dialog::{AppDialogSpec, app_button, app_dialog, dialog_layer};
use crate::widgets::dialog::{close_modal_view, open_modal};
use crate::widgets::field::{checkbox, text_field};

const ROW_HEIGHT: f32 = 40.0;

/// What the dialog is opened for.
#[derive(Clone, Debug, PartialEq)]
pub enum GroupDialogMode {
    /// A new group with `preset` ticked (unknown ids are dropped).
    New { preset: Vec<String> },
    /// The group `id`; the name field has the keyboard when `focus_name`.
    Edit { id: String, focus_name: bool },
}

pub struct GroupDialog {
    workspace: Workspace,
    /// The group as it was when the dialog opened (`None` for a new one).
    before: Option<Group>,
    rows: Vec<DialogRow>,
    /// Indices into `rows` that match the search, in order.
    shown: Vec<usize>,
    picks: Picks,
    name: Entity<InputState>,
    search: Entity<InputState>,
    list_focus: FocusHandle,
    /// Cancel and Create: Enter on them is theirs, not the dialog's.
    cancel_focus: FocusHandle,
    ok_focus: FocusHandle,
    scroll: ScrollHandle,
    /// The last save's failure.
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl GroupDialog {
    /// Reads the groups again (design §4.3) and opens the dialog. A group
    /// deleted elsewhere in the meantime is reported instead.
    pub fn open(workspace: &Workspace, mode: GroupDialogMode, window: &mut Window, cx: &mut App) {
        let before = {
            let groups = workspace.groups();
            let mut groups = groups.lock().unwrap_or_else(|e| e.into_inner());
            let known = match &mode {
                GroupDialogMode::Edit { id, .. } => Some(groups.get(id).map_or_else(|| id.clone(), |g| g.name.clone())),
                GroupDialogMode::New { .. } => None,
            };
            groups.reload();
            match (&mode, known) {
                (GroupDialogMode::Edit { id, .. }, Some(name)) => match groups.get(id) {
                    Some(g) => Some(g.clone()),
                    None => {
                        drop(groups);
                        report(&GroupsError::Gone(name), window, cx);
                        return;
                    }
                },
                _ => None,
            }
        };
        let rows = dialog_rows(&workspace.sessions().lock().unwrap_or_else(|e| e.into_inner()));
        let known: HashSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        let start: Vec<String> = match (&mode, &before) {
            (GroupDialogMode::New { preset }, _) => preset.iter().filter(|id| known.contains(id.as_str())).cloned().collect(),
            (_, Some(g)) => g.sessions.iter().filter(|id| known.contains(id.as_str())).cloned().collect(),
            _ => Vec::new(),
        };
        let first_name = before.as_ref().map(|g| g.name.clone()).unwrap_or_default();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(first_name).placeholder("Group name"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search sessions"));
        let focus = match &mode {
            GroupDialogMode::Edit { focus_name: false, .. } => search.read(cx).focus_handle(cx),
            _ => name.read(cx).focus_handle(cx),
        };
        let workspace = workspace.clone();
        let view = cx.new(|cx| {
            let subscriptions = vec![
                cx.subscribe_in(&search, window, |this: &mut GroupDialog, _, e: &InputEvent, _, cx| {
                    if matches!(e, InputEvent::Change) {
                        this.refilter(cx);
                    }
                }),
                cx.subscribe_in(&name, window, |_, _, e: &InputEvent, _, cx| {
                    if matches!(e, InputEvent::Change) {
                        cx.notify();
                    }
                }),
            ];
            let mut dialog = GroupDialog {
                workspace,
                before,
                shown: (0..rows.len()).collect(),
                rows,
                picks: Picks::new(start),
                name,
                search,
                list_focus: cx.focus_handle().tab_stop(true),
                cancel_focus: cx.focus_handle().tab_stop(true),
                ok_focus: cx.focus_handle().tab_stop(true),
                scroll: ScrollHandle::new(),
                error: None,
                _subscriptions: subscriptions,
            };
            dialog.refilter(cx);
            dialog
        });
        open_modal(window, cx, view, focus);
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_string();
        self.shown = (0..self.rows.len()).filter(|&i| row_matches(&self.rows[i], &query)).collect();
        self.picks.new_search();
        cx.notify();
    }

    fn shown_ids(&self) -> Vec<String> {
        self.shown.iter().map(|&i| self.rows[i].id.clone()).collect()
    }

    /// Why the name cannot be saved (`None` when it can, or is still blank).
    fn name_problem(&self, cx: &App) -> Option<GroupsError> {
        let name = self.name.read(cx).value().to_string();
        let groups = self.workspace.groups();
        let groups = groups.lock().unwrap_or_else(|e| e.into_inner());
        name_problem(&groups.groups(), &name, self.before.as_ref().map(|g| g.id.as_str()))
    }

    /// The line under the name: a taken name, else the last save's failure.
    fn problem(&self, cx: &App) -> Option<String> {
        match self.name_problem(cx) {
            Some(GroupsError::NameEmpty) | None => self.error.clone(),
            Some(e) => Some(e.to_string()),
        }
    }

    fn can_save(&self, cx: &App) -> bool {
        self.name_problem(cx).is_none()
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_save(cx) {
            return;
        }
        let name = self.name.read(cx).value().trim().to_string();
        let mut created = None;
        let ops = match &self.before {
            None => {
                let sessions: Vec<String> =
                    self.rows.iter().filter(|r| self.picks.is_picked(&r.id)).map(|r| r.id.clone()).collect();
                created = Some(sessions.clone());
                vec![GroupOp::Create { name, sessions }]
            }
            Some(before) => {
                let shown: HashSet<String> = self.rows.iter().map(|r| r.id.clone()).collect();
                edit_ops(before, &name, self.picks.picked(), &shown)
            }
        };
        match self.workspace.apply_group_ops(&ops) {
            Ok(_) => {
                let view: AnyView = cx.entity().into();
                close_modal_view(window, cx, &view);
                window.refresh();
                // A new group's sessions open as tabs.
                if let (Some(ids), Some(Some(root))) = (created, window.root::<Root>()) {
                    window.defer(cx, move |window, cx| {
                        root.update(cx, |r, cx| open_new_members(r, ids, window, cx));
                    });
                }
            }
            Err(e) => {
                self.error = Some(e.to_string());
                cx.notify();
            }
        }
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        let ctrl = m.control || m.platform;
        let only_ctrl = ctrl && !m.shift && !m.alt;
        let only_shift = m.shift && !ctrl && !m.alt;
        let shown = self.shown_ids();
        match e.keystroke.key.as_str() {
            "up" | "down" => {
                let delta = if e.keystroke.key == "down" { 1 } else { -1 };
                if only_shift {
                    self.picks.extend_by(delta, &shown);
                } else {
                    self.picks.move_by(delta, &shown);
                }
                self.scroll.scroll_to_item(self.picks.cursor());
            }
            "space" if only_ctrl || (!ctrl && self.list_focus.is_focused(window)) => {
                if !e.is_held {
                    self.picks.toggle(self.picks.cursor(), &shown);
                }
            }
            // From the search box Ctrl+A arrives as `SelectAll` (`select_all`).
            "a" if only_ctrl && self.list_focus.is_focused(window) => self.picks.pick_all(&shown),
            "enter" if !self.cancel_focus.is_focused(window) && !self.ok_focus.is_focused(window) => {
                if !e.is_held && !ctrl {
                    self.save(window, cx);
                }
            }
            _ => return,
        }
        cx.notify();
        cx.stop_propagation();
    }

    /// Ctrl+A in the empty search box ticks every shown row; with text it
    /// selects the text, and in the name field it is the field's own.
    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        let search = self.search.read(cx);
        if search.value().is_empty() && search.focus_handle(cx).is_focused(window) {
            let shown = self.shown_ids();
            self.picks.pick_all(&shown);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn render_row(&self, at: usize, row: &DialogRow, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = cx.global::<Theme>().palette();
        let picked = self.picks.is_picked(&row.id);
        let cursor = self.picks.cursor() == at;
        div()
            .id(("group-dialog-row", at))
            .debug_selector(move || format!("group-dialog-row-{at}"))
            .h(px(ROW_HEIGHT))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .px(px(8.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .when(picked, |d| d.bg(p.primary.with_alpha(0.08).hsla()))
            .when(cursor, |d| d.border_1().border_color(p.primary.with_alpha(0.6).hsla()))
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                let shown = this.shown_ids();
                this.picks.toggle(at, &shown);
                window.focus(&this.list_focus, cx);
                cx.notify();
            }))
            .child(checkbox(("group-dialog-check", at), picked))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(div().text_size(px(13.0)).text_color(p.text.hsla()).child(row.name.clone()))
                    .child(div().text_size(px(11.0)).text_color(p.dim_text(0.7).hsla()).child(row.subtitle.clone())),
            )
    }
}

impl Render for GroupDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let list_border = if self.list_focus.is_focused(window) { p.primary } else { p.primary.with_alpha(0.0) };
        let label = |text: &'static str| div().mt(px(8.0)).mb(px(4.0)).text_size(px(11.5)).text_color(p.dim_text(0.8).hsla()).child(text);
        let rows: Vec<_> = self.shown.clone().into_iter().enumerate().map(|(at, i)| self.render_row(at, &self.rows[i].clone(), cx)).collect();
        let problem = self.problem(cx);
        let body = div()
            .flex()
            .flex_col()
            // Before the fields: they bind ↑/↓ and Ctrl+A themselves.
            .capture_key_down(cx.listener(Self::on_key))
            .capture_action(cx.listener(Self::select_all))
            .child(label("Name"))
            .child(div().debug_selector(|| "group-dialog-name".into()).child(text_field(&self.name).dialog_style().padding(10.0, 8.0).text_size(13.0)))
            .when_some(problem, |d, problem| {
                d.child(
                    div()
                        .debug_selector(|| "group-dialog-error".into())
                        .mt(px(6.0))
                        .text_size(px(12.0))
                        .text_color(p.error.hsla())
                        .child(problem),
                )
            })
            .child(label("Search"))
            .child(
                div()
                    .debug_selector(|| "group-dialog-search".into())
                    .child(text_field(&self.search).dialog_style().padding(10.0, 8.0).text_size(13.0)),
            )
            .child(
                div()
                    .id("group-dialog-list")
                    .track_focus(&self.list_focus)
                    .mt(px(8.0))
                    .h(px(300.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(list_border.hsla())
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            );
        let count = div()
            .debug_selector(|| "group-dialog-count".into())
            .text_size(px(12.0))
            .text_color(p.dim_text(0.8).hsla())
            .child(format!("{} selected", self.picks.count()));
        let this = cx.entity();
        let ok_label = if self.before.is_some() { "Save" } else { "Create" };
        let ok = app_button("group-dialog-ok", ok_label, move |window, cx| this.update(cx, |d, cx| d.save(window, cx)))
            .primary()
            .focus(&self.ok_focus)
            .enabled(self.can_save(cx));
        let view: AnyView = cx.entity().into();
        let cancel = app_button("group-dialog-cancel", "Cancel", move |window, cx| close_modal_view(window, cx, &view)).focus(&self.cancel_focus);
        let title = if self.before.is_some() { "Edit Group" } else { "New Session Group" };
        let header = AppDialogSpec { title: title.into(), icon: IconName::FolderSpecialOutlined, danger: false, width: 560.0 };
        dialog_layer(app_dialog(header, body, vec![cancel.into_any_element(), ok.into_any_element()], Some(count.into_any_element()), cx))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};
    use nexus_core::sessions::model::SessionProfile;

    use crate::shell::root::test_support::{press_and_release, root_window, top_modal};

    use super::*;

    fn session(ws: &Workspace, name: &str) -> String {
        let mut p = SessionProfile::new(format!("sess_{name}"), name.into(), chrono::Local::now().naive_local());
        p.host = format!("{name}.example");
        ws.sessions().lock().unwrap().create_session(p).unwrap().id
    }

    fn workspace(root: &Entity<Root>, cx: &mut VisualTestContext) -> Workspace {
        root.read_with(cx, |r, _| r.workspace().clone())
    }

    fn open(ws: &Workspace, mode: GroupDialogMode, root: &Entity<Root>, cx: &mut VisualTestContext) -> Entity<GroupDialog> {
        cx.update(|window, cx| GroupDialog::open(ws, mode, window, cx));
        cx.run_until_parked();
        top_modal::<GroupDialog>(root, cx).expect("the group dialog")
    }

    fn click(selector: String, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(Box::leak(selector.clone().into_boxed_str())).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn row_of(d: &Entity<GroupDialog>, id: &str, cx: &mut VisualTestContext) -> usize {
        d.read_with(cx, |d, _| d.shown_ids().iter().position(|x| x == id).expect("the session is shown"))
    }

    fn focus_search(d: &Entity<GroupDialog>, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            let h = d.read(cx).search.read(cx).focus_handle(cx);
            window.focus(&h, cx);
        });
        cx.run_until_parked();
    }

    fn members(ws: &Workspace, name: &str) -> Vec<String> {
        let groups = ws.groups();
        let groups = groups.lock().unwrap();
        groups.groups().iter().find(|g| g.name == name).map(|g| g.sessions.clone()).unwrap_or_default()
    }

    #[gpui::test]
    fn create_saves_ticks_hidden_by_the_search(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.executor().allow_parking();
        let ws = workspace(&root, cx);
        let app = session(&ws, "kng1-app01");
        session(&ws, "kng1-db01");
        let web = session(&ws, "web");
        let d = open(&ws, GroupDialogMode::New { preset: vec![] }, &root, cx);
        click(format!("group-dialog-row-{}", row_of(&d, &app, cx)), cx);
        focus_search(&d, cx);
        cx.simulate_input("web");
        cx.run_until_parked();
        click(format!("group-dialog-row-{}", row_of(&d, &web, cx)), cx);
        assert_eq!(d.read_with(cx, |d, _| d.picks.count()), 2, "2 selected");
        cx.update(|window, cx| {
            let h = d.read(cx).name.read(cx).focus_handle(cx);
            window.focus(&h, cx);
        });
        cx.simulate_input("kng1");
        cx.run_until_parked();
        click("group-dialog-ok".into(), cx);
        assert!(top_modal::<GroupDialog>(&root, cx).is_none());
        assert_eq!(members(&ws, "kng1"), [app.clone(), web.clone()]);
        let view = root.read_with(cx, |r, _| r.nexus().clone());
        let open: Vec<String> = view.read_with(cx, |v, _| v.strip_tabs().into_iter().map(|t| t.profile_id).collect());
        assert_eq!(open, [app, web], "the new group's sessions open");
        view.update(cx, |v, cx| v.close_all(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_taken_name_disables_create(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = workspace(&root, cx);
        ws.apply_group_ops(&[GroupOp::Create { name: "Prod".into(), sessions: vec![] }]).unwrap();
        let d = open(&ws, GroupDialogMode::New { preset: vec![] }, &root, cx);
        cx.simulate_input(" prod ");
        cx.run_until_parked();
        assert_eq!(d.read_with(cx, |d, cx| d.problem(cx)).as_deref(), Some("A group with this name already exists."));
        click("group-dialog-ok".into(), cx);
        assert!(top_modal::<GroupDialog>(&root, cx).is_some());
        assert_eq!(ws.groups().lock().unwrap().groups().len(), 1);
    }

    #[gpui::test]
    fn editing_keeps_members_this_pc_does_not_know(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = workspace(&root, cx);
        let a = session(&ws, "alpha");
        let b = session(&ws, "beta");
        let id = ws.apply_group_ops(&[GroupOp::Create { name: "g".into(), sessions: vec![a.clone(), "sess_elsewhere".into()] }]).unwrap()[0].clone();
        let d = open(&ws, GroupDialogMode::Edit { id, focus_name: false }, &root, cx);
        click(format!("group-dialog-row-{}", row_of(&d, &b, cx)), cx);
        click("group-dialog-ok".into(), cx);
        let got = members(&ws, "g");
        assert!(got.contains(&"sess_elsewhere".to_string()) && got.contains(&a) && got.contains(&b), "{got:?}");
    }

    #[gpui::test]
    fn the_list_keys_work_from_the_name_and_search_fields(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = workspace(&root, cx);
        for name in ["a", "b", "c"] {
            session(&ws, name);
        }
        let d = open(&ws, GroupDialogMode::New { preset: vec![] }, &root, cx);
        let rows = d.read_with(cx, |d, _| d.shown.len());
        assert!(rows >= 3);
        // The name field has the keyboard.
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        assert_eq!(d.read_with(cx, |d, _| d.picks.cursor()), 1);
        cx.simulate_keystrokes("shift-down");
        cx.run_until_parked();
        assert_eq!(d.read_with(cx, |d, _| d.picks.count()), 2);
        // Ctrl+A in the empty search box ticks every row.
        focus_search(&d, cx);
        cx.simulate_keystrokes("ctrl-a");
        cx.run_until_parked();
        assert_eq!(d.read_with(cx, |d, _| d.picks.count()), rows);
        // Typing still types.
        cx.simulate_input("b c");
        cx.run_until_parked();
        assert_eq!(d.read_with(cx, |d, cx| d.search.read(cx).value().to_string()), "b c");
    }

    #[gpui::test]
    fn creating_a_group_opens_its_sessions(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        cx.executor().allow_parking();
        let ws = workspace(&root, cx);
        let (a, b) = (session(&ws, "a"), session(&ws, "b"));
        let view = root.read_with(cx, |r, _| r.nexus().clone());
        view.update(cx, |v, cx| v.open_profile(&a, cx)).expect("a opens");
        cx.run_until_parked();
        let d = open(&ws, GroupDialogMode::New { preset: vec![a.clone(), b.clone()] }, &root, cx);
        d.update_in(cx, |d, window, cx| {
            d.name.update(cx, |s, cx| s.set_value("app", window, cx));
            d.save(window, cx);
        });
        cx.run_until_parked();
        let open: Vec<String> = view.read_with(cx, |v, _| v.strip_tabs().into_iter().map(|t| t.profile_id).collect());
        assert_eq!(open, vec![a, b], "the missing member opens; a stays one tab");
        view.update(cx, |v, cx| v.close_all(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn editing_without_changes_writes_nothing(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = workspace(&root, cx);
        let a = session(&ws, "alpha");
        let id = ws.apply_group_ops(&[GroupOp::Create { name: "g".into(), sessions: vec![a] }]).unwrap()[0].clone();
        let file = ws.groups().lock().unwrap().folder().join(nexus_core::groups::GROUPS_FILE);
        std::fs::write(&file, std::fs::read_to_string(&file).unwrap().replace("\n", "\r\n")).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        open(&ws, GroupDialogMode::Edit { id, focus_name: true }, &root, cx);
        click("group-dialog-ok".into(), cx);
        assert!(top_modal::<GroupDialog>(&root, cx).is_none());
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }

    /// Name → Search → the sessions → Cancel, as in every form of Windows.
    #[gpui::test]
    fn tab_walks_the_fields_the_list_and_the_buttons(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = workspace(&root, cx);
        session(&ws, "alpha");
        let zeta = session(&ws, "zeta");
        let d = open(&ws, GroupDialogMode::New { preset: vec![] }, &root, cx);
        cx.simulate_input("mine");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("zeta");
        cx.run_until_parked();
        assert_eq!(d.read_with(cx, |d, cx| d.name.read(cx).value().to_string()), "mine");
        assert_eq!(d.read_with(cx, |d, _| d.shown_ids()), [zeta], "the search field was typed in");
        // One stop for the whole list, however many sessions there are.
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "space");
        assert_eq!(d.read_with(cx, |d, _| d.picks.count()), 1);
        // Enter on Cancel cancels: it does not create the group.
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "enter");
        assert!(top_modal::<GroupDialog>(&root, cx).is_none());
        assert!(ws.groups().lock().unwrap().groups().is_empty());
    }

    #[gpui::test]
    fn shift_tab_from_the_name_reaches_create(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = workspace(&root, cx);
        open(&ws, GroupDialogMode::New { preset: vec![] }, &root, cx);
        cx.simulate_input("mine");
        cx.simulate_keystrokes("shift-tab");
        press_and_release(cx, "space");
        assert!(top_modal::<GroupDialog>(&root, cx).is_none());
        assert_eq!(ws.groups().lock().unwrap().groups()[0].name, "mine");
    }

    /// Without a name Create is dead, and Tab passes it by.
    #[gpui::test]
    fn tab_skips_a_disabled_create(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let ws = workspace(&root, cx);
        open(&ws, GroupDialogMode::New { preset: vec![] }, &root, cx);
        cx.simulate_keystrokes("shift-tab");
        press_and_release(cx, "enter");
        assert!(top_modal::<GroupDialog>(&root, cx).is_none(), "Cancel had the keyboard");
    }
}
