//! The Change Credentials dialog (`change_credentials_dialog.dart`, commit
//! b9040a3): one username and/or password for the SSH sessions of a folder.

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{
    AnyElement, AnyView, App, AppContext, ClickEvent, Context, Div, Entity, Focusable, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window, div, px, svg,
};
use gpui_component::input::InputState;
use nexus_core::sessions::SessionsError;
use nexus_core::sessions::manager::{CredentialChange, CredentialChangeSummary, SessionManager};
use nexus_core::sessions::model::SessionProfile;

use crate::assets::IconName;
use crate::sessions::dialog::{lock, report_error};
use crate::shell::title_bar::dart_tooltip;
use crate::theme::Theme;
use crate::theme::palette::AppPalette;
use crate::widgets::app_dialog::{AppDialogSpec, DIALOG_WIDTH, app_button, dialog_layer, dialog_shell};
use crate::widgets::dialog::{close_modal_view, open_modal};
use crate::widgets::field::{checkbox, text_field};
use crate::widgets::fuzzy_dropdown::FuzzyDropdown;
use crate::widgets::key_focus::key_stop;

/// `_labelWidth`.
const LABEL_WIDTH: f32 = 130.0;
const HINT: &str = "Leave empty to keep";

/// One entry of the "Sessions with user" filter (`_UserOption`): the
/// username the change is limited to and the label with its session count.
/// `None` is every user, `Some("")` the sessions without one.
pub type UserChoice = (Option<String>, String);

/// `_userOptions`: `All users (n)`, then each username in `sessions` with its
/// count, sorted without regard to case. Sessions without a user are listed
/// as `(no user)`, first.
pub fn user_choices(sessions: &[&SessionProfile]) -> Vec<UserChoice> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for s in sessions {
        match counts.iter_mut().find(|(name, _)| *name == s.username) {
            Some((_, count)) => *count += 1,
            None => counts.push((s.username.as_str(), 1)),
        }
    }
    counts.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then_with(|| a.0.cmp(b.0)));
    let all = (None, format!("All users ({})", sessions.len()));
    let users = counts.into_iter().map(|(name, count)| {
        let shown = if name.is_empty() { "(no user)" } else { name };
        (Some(name.to_string()), format!("{shown} ({count})"))
    });
    std::iter::once(all).chain(users).collect()
}

/// `initState`: the only user when the folder has exactly one, else all.
pub fn preselected_user(choices: &[UserChoice]) -> usize {
    usize::from(choices.len() == 2)
}

pub fn summary_text(s: &CredentialChangeSummary) -> String {
    if s.sessions == 0 {
        "No sessions will change.".to_string()
    } else {
        format!("{} session(s) will be updated: username on {}, password on {}.", s.sessions, s.usernames, s.passwords)
    }
}

type OnDone = Rc<dyn Fn(usize, &mut Window, &mut App)>;

pub struct ChangeCredentialsDialog {
    sessions: Arc<Mutex<SessionManager>>,
    folder_id: String,
    folder_name: String,
    username: Entity<InputState>,
    password: Entity<InputState>,
    /// `_userOptions()` for the scope on screen, and the one that is picked
    /// (`_onlyUsername`).
    choices: Vec<UserChoice>,
    selected: usize,
    users: Entity<FuzzyDropdown<UserChoice>>,
    include_subfolders: bool,
    obscure_password: bool,
    on_done: OnDone,
    _subscriptions: Vec<Subscription>,
}

impl ChangeCredentialsDialog {
    /// Opens the dialog for the folder `folder_id`; `None` when there is no
    /// such folder. After Apply, once the dialog is closed, `on_done` gets
    /// the number of sessions that hold the new login. Cancel calls nothing.
    pub fn open(
        sessions: Arc<Mutex<SessionManager>>,
        folder_id: String,
        window: &mut Window,
        cx: &mut App,
        on_done: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Option<Entity<ChangeCredentialsDialog>> {
        let folder_name = lock(&sessions).folders().iter().find(|f| f.id == folder_id)?.name.clone();
        let username = cx.new(|cx| InputState::new(window, cx).placeholder(HINT));
        let password = cx.new(|cx| InputState::new(window, cx).placeholder(HINT).masked(true));
        // `autofocus` on the username.
        let focus = username.read(cx).focus_handle(cx);
        let view = cx.new(|cx| {
            // The summary and Apply follow the fields (`onChanged`).
            let subscriptions =
                vec![cx.observe(&username, |_, _, cx| cx.notify()), cx.observe(&password, |_, _, cx| cx.notify())];
            let choices = user_choices(&lock(&sessions).sessions_in_folder(&folder_id, false));
            let selected = preselected_user(&choices);
            let users = Self::dropdown(&choices, selected, cx);
            ChangeCredentialsDialog {
                sessions,
                folder_id,
                folder_name,
                username,
                password,
                choices,
                selected,
                users,
                include_subfolders: false,
                obscure_password: true,
                on_done: Rc::new(on_done),
                _subscriptions: subscriptions,
            }
        });
        open_modal(window, cx, view.clone(), focus);
        Some(view)
    }

    /// The frame title; the folder name is shown as written (`rawTitle`).
    fn title(&self) -> String {
        format!("Change Credentials - {}", self.folder_name)
    }

    fn dropdown(choices: &[UserChoice], selected: usize, cx: &mut Context<Self>) -> Entity<FuzzyDropdown<UserChoice>> {
        let this = cx.entity().downgrade();
        let items = choices.to_vec();
        cx.new(|_| {
            FuzzyDropdown::new(items, |choice: &UserChoice| choice.1.clone(), Some(selected), move |choice: &UserChoice, _, cx| {
                let _ = this.update(cx, |d, cx| d.pick_user(choice.0.as_deref(), cx));
            })
        })
    }

    fn pick_user(&mut self, username: Option<&str>, cx: &mut Context<Self>) {
        if let Some(i) = self.choices.iter().position(|c| c.0.as_deref() == username) {
            self.selected = i;
            cx.notify();
        }
    }

    /// The checkbox: the users and their counts follow the scope. A user
    /// only present in the other scope falls back to all.
    fn set_include_subfolders(&mut self, value: bool, cx: &mut Context<Self>) {
        if self.include_subfolders == value {
            return;
        }
        let only = self.choices[self.selected].0.clone();
        self.include_subfolders = value;
        self.choices = user_choices(&lock(&self.sessions).sessions_in_folder(&self.folder_id, value));
        self.selected = self.choices.iter().position(|c| c.0 == only).unwrap_or(0);
        self.users = Self::dropdown(&self.choices, self.selected, cx);
        cx.notify();
    }

    fn toggle_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.obscure_password = !self.obscure_password;
        let masked = self.obscure_password;
        self.password.update(cx, |s, cx| s.set_masked(masked, window, cx));
        cx.notify();
    }

    /// Runs `f` with what the dialog asks for right now.
    fn with_change<R>(&self, cx: &App, f: impl FnOnce(&CredentialChange) -> R) -> R {
        let (username, password) = (self.username.read(cx).value(), self.password.read(cx).value());
        f(&CredentialChange {
            folder_id: &self.folder_id,
            include_subfolders: self.include_subfolders,
            only_username: self.choices[self.selected].0.as_deref(),
            new_username: &username,
            new_password: &password,
        })
    }

    fn summary(&self, cx: &App) -> CredentialChangeSummary {
        self.with_change(cx, |change| lock(&self.sessions).summarize_credential_change(change))
    }

    /// `_apply`. It does nothing while nothing would change, as the disabled
    /// button.
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (planned, result, left) = self.with_change(cx, |change| {
            let mut m = lock(&self.sessions);
            let planned = m.summarize_credential_change(change).sessions;
            if planned == 0 {
                return (0, Ok(0), 0);
            }
            let result = m.change_credentials(change);
            // What a refused write put back is still to change. When the
            // folder could not be read again, memory still shows the change
            // that was not written: all of it is still to do.
            let left = if m.load_error().is_some() { planned } else { m.summarize_credential_change(change).sessions };
            (planned, result, left)
        });
        if planned == 0 {
            return;
        }
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
        match result {
            Ok(changed) => (self.on_done)(changed, window, cx),
            // The folder refused some files, and the Sessions window says
            // which. The other sessions hold the new login.
            Err(SessionsError::Storage(_)) => (self.on_done)(planned.saturating_sub(left), window, cx),
            Err(e) => report_error("Cannot change credentials", &e, 4, window, cx),
        }
    }

    #[cfg(test)]
    pub(crate) fn type_username(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.username.update(cx, |s, cx| s.set_value(text, window, cx));
    }
}

/// The row label: 12 px `textSecondary` in a 130 px box.
fn label(text: &'static str, p: &AppPalette) -> Div {
    div().w(px(LABEL_WIDTH)).flex_shrink_0().text_size(px(12.0)).text_color(p.text.hsla()).child(text)
}

/// `_buildField`: the label, then the control filling the row.
fn row(text: &'static str, control: AnyElement, p: &AppPalette) -> Div {
    div().flex().flex_row().items_center().child(label(text, p)).child(div().flex_1().min_w_0().child(control))
}

fn gap(height: f32) -> Div {
    div().h(px(height)).flex_shrink_0()
}

impl Render for ChangeCredentialsDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let summary = self.summary(cx);
        let obscured = self.obscure_password;
        let eye = div()
            .id("cred-password-visibility")
            .debug_selector(|| "cred-password-visibility".to_string())
            .ml(px(8.0))
            .flex_shrink_0()
            .cursor_pointer()
            .tooltip(dart_tooltip(if obscured { "Show password" } else { "Hide password" }))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_password(window, cx)))
            .child(
                svg()
                    .path(if obscured { IconName::VisibilityOff } else { IconName::Visibility }.path())
                    .size(px(16.0))
                    .text_color(p.text.hsla()),
            );
        let eye = key_stop("cred-password-visibility", eye);
        // `CheckboxListTile`: the box leads and the whole tile toggles.
        let this = cx.entity().downgrade();
        let (tile_this, checked) = (this.clone(), self.include_subfolders);
        let tile = div()
            .id("cred-include-subfolders")
            .debug_selector(|| "cred-include-subfolders".to_string())
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| {
                let _ = tile_this.update(cx, |d, cx| d.set_include_subfolders(!checked, cx));
            })
            .child(checkbox("cred-include-subfolders-box", checked).on_change(move |value, _, cx| {
                let _ = this.update(cx, |d, cx| d.set_include_subfolders(value, cx));
            }))
            .child(
                div()
                    .ml(px(16.0))
                    .flex_1()
                    .text_size(px(12.0))
                    .text_color(p.primary_text().hsla())
                    .child("Include subfolders"),
            );
        let summary_line = div()
            .debug_selector(|| "cred-summary".to_string())
            .text_size(px(12.0))
            .text_color(if summary.sessions == 0 { p.muted() } else { p.primary_text() }.hsla())
            .child(summary_text(&summary));
        let username = text_field(&self.username).dialog_style().text_size(12.0);
        let password = text_field(&self.password).dialog_style().text_size(12.0).suffix(eye);
        let content = div()
            .p(px(16.0))
            .flex()
            .flex_col()
            .child(row("Sessions with user:", self.users.clone().into_any_element(), p))
            .child(gap(10.0))
            .child(row("New username:", username.into_any_element(), p))
            .child(gap(10.0))
            .child(row("New password:", password.into_any_element(), p))
            .child(gap(6.0))
            .child(tile)
            .child(gap(6.0))
            .child(summary_line);

        let view: AnyView = cx.entity().into();
        let cancel = app_button("cred-cancel", "Cancel", move |window, cx| close_modal_view(window, cx, &view));
        let this = cx.entity();
        let apply = app_button("cred-apply", "Apply", move |window, cx| this.update(cx, |d, cx| d.apply(window, cx)))
            .primary()
            .enabled(summary.sessions > 0);
        let header = AppDialogSpec { title: self.title().into(), icon: IconName::Key, danger: false, width: DIALOG_WIDTH };
        dialog_layer(dialog_shell(header, content, vec![cancel.into_any_element(), apply.into_any_element()], None, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    use gpui::{TestAppContext, VisualTestContext};
    use nexus_core::sessions::model::{AuthMethod, SessionProtocol};

    use crate::shell::root::Root;
    use crate::shell::root::test_support::{modal_count, press_and_release, root_window};

    fn profile(id: &str, parent: &str, username: &str, password: &str) -> SessionProfile {
        let mut p = SessionProfile::new(id.into(), id.into(), chrono::Local::now().naive_local());
        p.parent_id = Some(parent.into());
        p.protocol = SessionProtocol::Ssh;
        p.host = format!("{id}.example");
        p.username = username.into();
        p.auth_method = AuthMethod::Password;
        p.password = password.into();
        p
    }

    // 'shows users with counts ...' and 'lists sessions without a user as
    // (no user)' (the labels).
    #[test]
    fn user_choices_count_and_sort() {
        let all = [
            profile("1", "f", "root", ""),
            profile("2", "f", "admin", ""),
            profile("3", "f", "", ""),
            profile("4", "f", "Bob", ""),
            profile("5", "f", "admin", ""),
        ];
        let choices = user_choices(&all.iter().collect::<Vec<_>>());
        let labels: Vec<&str> = choices.iter().map(|c| c.1.as_str()).collect();
        assert_eq!(labels, ["All users (5)", "(no user) (1)", "admin (2)", "Bob (1)", "root (1)"]);
        let users: Vec<Option<&str>> = choices.iter().map(|c| c.0.as_deref()).collect();
        assert_eq!(users, [None, Some(""), Some("admin"), Some("Bob"), Some("root")]);
        assert_eq!(user_choices(&[]), [(None, "All users (0)".to_string())]);
    }

    // 'preselects the user when the folder has only one'
    #[test]
    fn the_only_user_is_preselected() {
        let one = [profile("1", "f", "admin", ""), profile("2", "f", "admin", "")];
        assert_eq!(preselected_user(&user_choices(&one.iter().collect::<Vec<_>>())), 1);
        let two = [profile("1", "f", "admin", ""), profile("2", "f", "root", "")];
        assert_eq!(preselected_user(&user_choices(&two.iter().collect::<Vec<_>>())), 0);
        assert_eq!(preselected_user(&user_choices(&[])), 0);
    }

    #[test]
    fn summary_texts_match_dart() {
        assert_eq!(summary_text(&CredentialChangeSummary::default()), "No sessions will change.");
        assert_eq!(
            summary_text(&CredentialChangeSummary { sessions: 4, usernames: 4, passwords: 3 }),
            "4 session(s) will be updated: username on 4, password on 3."
        );
        assert_eq!(
            summary_text(&CredentialChangeSummary { sessions: 3, usernames: 0, passwords: 3 }),
            "3 session(s) will be updated: username on 0, password on 3."
        );
    }

    /// The Dart test's tree: F { a1, a2 (key), r1, n1 (no user), l1 (local),
    /// Sub { s1 } } and Other { o1 }. Returns the ids of F and Other.
    fn tree(sessions: &Arc<Mutex<SessionManager>>) -> (String, String) {
        let mut m = lock(sessions);
        let f = m.create_folder(None, "F", "").unwrap().id;
        let sub = m.create_folder(Some(&f), "Sub", "").unwrap().id;
        let other = m.create_folder(None, "Other", "").unwrap().id;
        let mut key = profile("a2", &f, "admin", "");
        key.auth_method = AuthMethod::PrivateKey;
        let mut local = profile("l1", &f, "", "");
        local.protocol = SessionProtocol::Local;
        let all = [
            profile("a1", &f, "admin", "old"),
            key,
            profile("r1", &f, "root", "old"),
            profile("n1", &f, "", "old"),
            local,
            profile("s1", &sub, "admin", "old"),
            profile("o1", &other, "admin", "old"),
        ];
        for p in all {
            m.create_session(p).unwrap();
        }
        (f, other)
    }

    type Done = Rc<RefCell<Vec<usize>>>;

    fn sessions_of(root: &Entity<Root>, cx: &mut VisualTestContext) -> Arc<Mutex<SessionManager>> {
        root.read_with(cx, |r, _| r.workspace().sessions())
    }

    fn open(
        sessions: &Arc<Mutex<SessionManager>>,
        folder: &str,
        cx: &mut VisualTestContext,
    ) -> (Entity<ChangeCredentialsDialog>, Done) {
        let done: Done = Rc::default();
        let log = done.clone();
        let (sessions, folder) = (sessions.clone(), folder.to_string());
        let dialog = cx
            .update(|window, cx| {
                ChangeCredentialsDialog::open(sessions, folder, window, cx, move |changed, _, _| log.borrow_mut().push(changed))
            })
            .expect("the folder exists");
        cx.run_until_parked();
        (dialog, done)
    }

    fn set(state: &Entity<InputState>, text: &str, cx: &mut VisualTestContext) {
        let text = text.to_string();
        cx.update(|window, cx| state.update(cx, |s, cx| s.set_value(text, window, cx)));
        cx.run_until_parked();
    }

    fn set_password(dialog: &Entity<ChangeCredentialsDialog>, text: &str, cx: &mut VisualTestContext) {
        let field = dialog.read_with(cx, |d, _| d.password.clone());
        set(&field, text, cx);
    }

    fn summary(dialog: &Entity<ChangeCredentialsDialog>, cx: &mut VisualTestContext) -> String {
        dialog.read_with(cx, |d, cx| summary_text(&d.summary(cx)))
    }

    fn picked(dialog: &Entity<ChangeCredentialsDialog>, cx: &mut VisualTestContext) -> String {
        dialog.read_with(cx, |d, _| d.choices[d.selected].1.clone())
    }

    fn press(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn password_of(sessions: &Arc<Mutex<SessionManager>>, id: &str) -> String {
        lock(sessions).sessions().iter().find(|s| s.id == id).expect("the session").password.clone()
    }

    // 'shows users with counts and a disabled Apply', 'uses the shared
    // dialog frame ..., with the folder name verbatim' and 'a disabled Apply
    // does nothing when clicked'
    #[gpui::test]
    fn apply_is_disabled_when_nothing_changes(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, _) = tree(&sessions);
        let (dialog, done) = open(&sessions, &f, cx);

        assert_eq!(dialog.read_with(cx, |d, _| d.title()), "Change Credentials - F");
        assert_eq!(picked(&dialog, cx), "All users (4)");
        assert_eq!(summary(&dialog, cx), "No sessions will change.");
        assert!(cx.debug_bounds("app-dialog-header").is_some(), "the shared frame");

        press("cred-apply", cx);
        assert_eq!(modal_count(&root, cx), 1, "still open");
        dialog.update_in(cx, |d, window, cx| d.apply(window, cx));
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        assert!(done.borrow().is_empty());
        assert_eq!(password_of(&sessions, "a1"), "old");
    }

    /// Final review: the folder is gone, so the change was not written and
    /// the manager is read-only. Nothing may be reported as updated.
    #[gpui::test]
    fn nothing_counts_as_updated_when_the_folder_cannot_be_read_again(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, _) = tree(&sessions);
        let (dialog, done) = open(&sessions, &f, cx);
        dialog.update_in(cx, |d, window, cx| d.type_username("ops", window, cx));
        cx.run_until_parked();
        // Behind the app's back, a file takes the sessions folder's place.
        let folder = lock(&sessions).storage_folder().to_path_buf();
        std::fs::remove_dir_all(&folder).unwrap();
        std::fs::write(&folder, b"not a folder").unwrap();

        press("cred-apply", cx);

        assert!(lock(&sessions).load_error().is_some(), "the folder could not be read again");
        assert_eq!(*done.borrow(), [0], "nothing was written, so nothing is reported as updated");
        assert_eq!(modal_count(&root, cx), 0, "the dialog closed");
    }

    // 'summary follows the fields'
    #[gpui::test]
    fn the_summary_follows_the_fields(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, _) = tree(&sessions);
        let (dialog, _) = open(&sessions, &f, cx);

        set_password(&dialog, "new", cx);
        assert_eq!(summary(&dialog, cx), "3 session(s) will be updated: username on 0, password on 3.");
        let username = dialog.read_with(cx, |d, _| d.username.clone());
        set(&username, "ops", cx);
        assert_eq!(summary(&dialog, cx), "4 session(s) will be updated: username on 4, password on 3.");
    }

    // 'include subfolders widens the scope'
    #[gpui::test]
    fn include_subfolders_widens_the_scope(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, _) = tree(&sessions);
        let (dialog, _) = open(&sessions, &f, cx);
        set_password(&dialog, "new", cx);

        press("cred-include-subfolders", cx);
        assert!(dialog.read_with(cx, |d, _| d.include_subfolders));
        assert!(summary(&dialog, cx).starts_with("4 session(s)"), "{}", summary(&dialog, cx));
        assert_eq!(picked(&dialog, cx), "All users (5)");

        // A picked user stays picked while the other scope has it too, with
        // the new count; one it does not have falls back to all.
        dialog.update(cx, |d, cx| d.pick_user(Some("admin"), cx));
        assert_eq!(picked(&dialog, cx), "admin (3)");
        press("cred-include-subfolders", cx);
        assert_eq!(picked(&dialog, cx), "admin (2)");
    }

    #[gpui::test]
    fn a_user_only_the_subfolders_have_falls_back_to_all(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, _) = tree(&sessions);
        let sub = lock(&sessions).folders().iter().find(|x| x.name == "Sub").unwrap().id.clone();
        lock(&sessions).create_session(profile("d1", &sub, "deep", "old")).unwrap();
        let (dialog, _) = open(&sessions, &f, cx);

        press("cred-include-subfolders", cx);
        dialog.update(cx, |d, cx| d.pick_user(Some("deep"), cx));
        assert_eq!(picked(&dialog, cx), "deep (1)");
        press("cred-include-subfolders", cx);
        assert_eq!(picked(&dialog, cx), "All users (4)");
    }

    // 'preselects the user when the folder has only one' and 'lists sessions
    // without a user as (no user)'
    #[gpui::test]
    fn the_only_user_of_a_folder_is_picked_on_open(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, other) = tree(&sessions);
        let (dialog, _) = open(&sessions, &other, cx);
        assert_eq!(picked(&dialog, cx), "admin (1)");
        press("cred-cancel", cx);

        for id in ["a1", "a2", "r1"] {
            lock(&sessions).delete_session(id).unwrap();
        }
        let (dialog, _) = open(&sessions, &f, cx);
        assert_eq!(picked(&dialog, cx), "(no user) (1)");
    }

    // 'apply updates the sessions and returns the count'
    #[gpui::test]
    fn apply_updates_and_reports_the_count(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, _) = tree(&sessions);
        let (dialog, done) = open(&sessions, &f, cx);
        set_password(&dialog, "new", cx);

        press("cred-apply", cx);
        assert_eq!(modal_count(&root, cx), 0, "closed");
        assert_eq!(*done.borrow(), [3]);
        assert_eq!(password_of(&sessions, "a1"), "new");
        assert_eq!(password_of(&sessions, "a2"), "", "a key login gets no password");
        assert_eq!(password_of(&sessions, "s1"), "old", "the subfolder was not asked for");
        assert_eq!(password_of(&sessions, "o1"), "old");
    }

    // 'cancel changes nothing'
    #[gpui::test]
    fn cancel_changes_nothing(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, _) = tree(&sessions);
        let (dialog, done) = open(&sessions, &f, cx);
        set_password(&dialog, "new", cx);

        press("cred-cancel", cx);
        assert_eq!(modal_count(&root, cx), 0);
        assert!(done.borrow().is_empty());
        assert_eq!(password_of(&sessions, "a1"), "old");
    }

    // 'password field is obscured until toggled'
    #[gpui::test]
    fn the_password_is_hidden_until_toggled(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, _) = tree(&sessions);
        let (dialog, _) = open(&sessions, &f, cx);
        assert!(dialog.read_with(cx, |d, _| d.obscure_password));
        press("cred-password-visibility", cx);
        assert!(!dialog.read_with(cx, |d, _| d.obscure_password));
        press("cred-password-visibility", cx);
        assert!(dialog.read_with(cx, |d, _| d.obscure_password));
    }

    fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = find_file(&path, name) {
                    return Some(found);
                }
            } else if path.file_name().is_some_and(|n| n == name) {
                return Some(path);
            }
        }
        None
    }

    /// A session file changed outside the app is not overwritten. The count
    /// is what really holds the new login, and nothing reports a failure.
    #[gpui::test]
    fn a_file_the_folder_refused_is_not_counted(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let f = lock(&sessions).create_folder(None, "F", "").unwrap().id;
        for id in ["x1", "y1"] {
            lock(&sessions).create_session(profile(id, &f, "admin", "old")).unwrap();
        }
        let folder = lock(&sessions).storage_folder().to_path_buf();
        let file = find_file(&folder, "y1.nxsh").expect("the session file");
        let text = std::fs::read_to_string(&file).unwrap().replacen("y1.example", "y1.outside", 1);
        std::fs::write(&file, text).unwrap();

        let (dialog, done) = open(&sessions, &f, cx);
        set_password(&dialog, "new", cx);
        assert!(summary(&dialog, cx).starts_with("2 session(s)"));
        press("cred-apply", cx);

        assert_eq!(modal_count(&root, cx), 0, "closed");
        assert_eq!(password_of(&sessions, "x1"), "new");
        assert_eq!(password_of(&sessions, "y1"), "old", "the changed file was left alone");
        assert_eq!(*done.borrow(), [1], "only what was updated");
        assert!(lock(&sessions).storage_warning().is_some(), "the Sessions window says which");
        assert_eq!(root.read_with(cx, |r, _| r.toast_text()), None, "no failure toast");
    }

    #[gpui::test]
    fn tab_walks_the_fields_and_the_boxes(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = sessions_of(&root, cx);
        let (f, _) = tree(&sessions);
        let (dialog, done) = open(&sessions, &f, cx);
        cx.simulate_input("me");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("secret");
        let typed = dialog.read_with(cx, |d, cx| (d.username.read(cx).value().to_string(), d.password.read(cx).value().to_string()));
        assert_eq!(typed, ("me".to_string(), "secret".to_string()));
        // The eye, then "Include subfolders".
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "space");
        assert!(!dialog.read_with(cx, |d, _| d.obscure_password));
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "space");
        assert!(dialog.read_with(cx, |d, _| d.include_subfolders));
        // Back over the eye and the two fields to the list of users.
        cx.simulate_keystrokes("shift-tab shift-tab shift-tab shift-tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 2);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        // Backwards from the first stop: Apply is the last, Cancel before it.
        cx.simulate_keystrokes("shift-tab shift-tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 0);
        assert!(done.borrow().is_empty(), "Cancel changed nothing");
    }
}
