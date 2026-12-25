//! The session Properties dialog view (`session_properties_dialog.dart`,
//! commit 313ba7f): the category list on the left, one page per category,
//! OK / Connect / Cancel on the right and the error strip under the title.

use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use gpui::{
    AnyElement, AnyView, App, AppContext, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, WeakEntity,
    Window, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{InputState, Textarea, TextareaState};
use nexus_core::sessions::manager::SessionManager;
use nexus_core::sessions::model::{
    AuthMethod, DEFAULT_SCROLLBACK_LINES, JumpHostMode, SessionProfile, SessionProtocol, TunnelMode,
};

use crate::assets::IconName;
use crate::properties::form::{
    Category, PropertiesForm, WebLinkRow, auth_label, jump_mode_label, mac_choices, mac_label, protocol_label,
    tunnel_mode_label,
};
use crate::shell::root::Root;
use crate::shell::title_bar::dart_tooltip;
use crate::shell::toast::ToastKind;
use crate::theme::Theme;
use crate::theme::palette::AppPalette;
use crate::widgets::app_dialog::app_button;
use crate::widgets::dialog::{DraggableDialog, ModalOptions, close_modal, open_modal_with};
use crate::widgets::field::{TextField, checkbox, text_field};
use crate::widgets::fuzzy_dropdown::FuzzyDropdown;
use crate::widgets::key_focus::{key_stop, reveal_in, reveal_mark};

/// Called after a successful save with the stored profile and whether
/// Connect (rather than OK) was pressed.
type OnSaved = Rc<dyn Fn(SessionProfile, bool, &mut Window, &mut App)>;

/// `_buildTextField` `labelWidth` default, and the Tunneling page's.
const LABEL_WIDTH: f32 = 110.0;
const TUNNEL_LABEL_WIDTH: f32 = 130.0;

fn lock(sessions: &Arc<Mutex<SessionManager>>) -> MutexGuard<'_, SessionManager> {
    sessions.lock().unwrap_or_else(|e| e.into_inner())
}

/// The name and URL fields of one web link row (`_webLinkRows`).
pub struct WebLinkInputs {
    pub name: Entity<InputState>,
    pub url: Entity<InputState>,
}

/// The URL field's hint: only the first row may be left empty.
fn web_url_hint(index: usize) -> &'static str {
    if index == 0 {
        "https://127.0.0.1:9200 (127.0.0.1 = the server itself; empty = https://<Host>)"
    } else {
        "https://127.0.0.1:9200 (127.0.0.1 = the server itself)"
    }
}

impl WebLinkInputs {
    fn new(row: &WebLinkRow, index: usize, window: &mut Window, cx: &mut App) -> Self {
        let (name, url) = (row.name.clone(), row.url.clone());
        WebLinkInputs {
            name: cx.new(|cx| InputState::new(window, cx).default_value(name).placeholder("Name")),
            url: cx.new(|cx| InputState::new(window, cx).default_value(url).placeholder(web_url_hint(index))),
        }
    }
}

/// One text state per Dart `TextEditingController`.
pub struct Inputs {
    pub name: Entity<InputState>,
    pub host: Entity<InputState>,
    pub port: Entity<InputState>,
    pub fallback_host: Entity<InputState>,
    /// One per web link row, in the order on screen.
    pub web_links: Vec<WebLinkInputs>,
    pub custom_ssh_options: Entity<InputState>,
    pub description: Entity<TextareaState>,
    pub reconnect_interval: Entity<InputState>,
    pub reconnect_limit: Entity<InputState>,
    pub username: Entity<InputState>,
    pub password: Entity<InputState>,
    pub key_path: Entity<InputState>,
    pub key_passphrase: Entity<InputState>,
    pub login_script: Entity<TextareaState>,
    pub jump_host: Entity<InputState>,
    pub jump_port: Entity<InputState>,
    pub jump_fallback: Entity<InputState>,
    pub jump_username: Entity<InputState>,
    pub jump_password: Entity<InputState>,
    pub font_size: Entity<InputState>,
    pub scrollback: Entity<InputState>,
}

impl Inputs {
    fn new(f: &PropertiesForm, window: &mut Window, cx: &mut App) -> Self {
        let mut line = |value: &str, hint: Option<&str>, masked: bool| {
            let (value, hint) = (value.to_string(), hint.map(str::to_string));
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).default_value(value).masked(masked);
                if let Some(hint) = hint {
                    s = s.placeholder(hint);
                }
                s
            })
        };
        let name = line(&f.name, None, false);
        let host = line(&f.host, Some("192.168.1.100 or domain"), false);
        let port = line(&f.port, None, false);
        let fallback_host = line(&f.fallback_host, Some("Optional secondary IP/host"), false);
        let custom_ssh_options = line(
            &f.custom_ssh_options,
            Some("e.g. -o MACs=hmac-sha1 -o KexAlgorithms=+diffie-hellman-group1-sha1"),
            false,
        );
        let reconnect_interval = line(&f.reconnect_interval_sec, None, false);
        let reconnect_limit = line(&f.reconnect_limit_min, None, false);
        let username = line(&f.username, None, false);
        let password = line(&f.password, None, true);
        let key_path = line(&f.private_key_path, Some("/path/to/id_rsa or .pem"), false);
        let key_passphrase = line(&f.private_key_passphrase, None, true);
        let jump_host = line(&f.custom_jump_host, None, false);
        let jump_port = line(&f.custom_jump_port, None, false);
        let jump_fallback = line(&f.custom_jump_fallback_host, None, false);
        let jump_username = line(&f.custom_jump_username, None, false);
        let jump_password = line(&f.custom_jump_password, None, true);
        let font_size = line(&f.custom_font_size, Some("Leave empty for default (14)"), false);
        let scrollback = line(&f.scrollback_lines, Some(&DEFAULT_SCROLLBACK_LINES.to_string()), false);
        let web_links = f.web_links.iter().enumerate().map(|(i, row)| WebLinkInputs::new(row, i, window, cx)).collect();
        let (description, script) = (f.description.clone(), f.login_script.clone());
        let description = cx.new(|cx| TextareaState::new(window, cx).rows(2).default_value(description));
        let login_script = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(4)
                .placeholder("e.g.\nsudo su -\nexport TERM=xterm-256color")
                .default_value(script)
        });
        Inputs {
            name,
            host,
            port,
            fallback_host,
            web_links,
            custom_ssh_options,
            description,
            reconnect_interval,
            reconnect_limit,
            username,
            password,
            key_path,
            key_passphrase,
            login_script,
            jump_host,
            jump_port,
            jump_fallback,
            jump_username,
            jump_password,
            font_size,
            scrollback,
        }
    }

    /// The texts into the form, as `_validateAndSave` reads the controllers.
    fn read_into(&self, f: &mut PropertiesForm, cx: &App) {
        let v = |e: &Entity<InputState>| e.read(cx).value().to_string();
        f.name = v(&self.name);
        f.host = v(&self.host);
        f.port = v(&self.port);
        f.fallback_host = v(&self.fallback_host);
        // One form row per row on screen, in order.
        f.web_links = self.web_links.iter().map(|row| WebLinkRow { name: v(&row.name), url: v(&row.url) }).collect();
        f.custom_ssh_options = v(&self.custom_ssh_options);
        f.description = self.description.read(cx).value().to_string();
        f.reconnect_interval_sec = v(&self.reconnect_interval);
        f.reconnect_limit_min = v(&self.reconnect_limit);
        f.username = v(&self.username);
        f.password = v(&self.password);
        f.private_key_path = v(&self.key_path);
        f.private_key_passphrase = v(&self.key_passphrase);
        f.login_script = self.login_script.read(cx).value().to_string();
        f.custom_jump_host = v(&self.jump_host);
        f.custom_jump_port = v(&self.jump_port);
        f.custom_jump_fallback_host = v(&self.jump_fallback);
        f.custom_jump_username = v(&self.jump_username);
        f.custom_jump_password = v(&self.jump_password);
        f.custom_font_size = v(&self.font_size);
        f.scrollback_lines = v(&self.scrollback);
    }
}

struct Dropdowns {
    folder: Entity<FuzzyDropdown<(Option<String>, String)>>,
    protocol: Entity<FuzzyDropdown<SessionProtocol>>,
    mac: Entity<FuzzyDropdown<&'static str>>,
    auth: Entity<FuzzyDropdown<AuthMethod>>,
    jump_mode: Entity<FuzzyDropdown<JumpHostMode>>,
    jump_session: Entity<FuzzyDropdown<(String, String)>>,
    tunnel: Entity<FuzzyDropdown<TunnelMode>>,
}

/// A dropdown whose pick `apply` writes into the form.
fn dropdown<T: Clone + 'static>(
    items: Vec<T>,
    label: fn(&T) -> String,
    selected: Option<usize>,
    this: &WeakEntity<PropertiesDialog>,
    apply: fn(&mut PropertiesForm, &T),
    cx: &mut App,
) -> Entity<FuzzyDropdown<T>> {
    let this = this.clone();
    cx.new(|_| {
        FuzzyDropdown::new(items, label, selected, move |item, _, cx| {
            let _ = this.update(cx, |d, cx| {
                apply(&mut d.form, item);
                cx.notify();
            });
        })
    })
}

fn index_of<T: PartialEq>(items: &[T], item: &T) -> Option<usize> {
    items.iter().position(|i| i == item)
}

impl Dropdowns {
    fn new(f: &PropertiesForm, m: &SessionManager, this: &WeakEntity<PropertiesDialog>, cx: &mut App) -> Self {
        let folders = PropertiesForm::folder_choices(m);
        // `?? sortedItems.first`: an unknown folder shows the root.
        let at = folders.iter().position(|(id, _)| *id == f.parent_id).unwrap_or(0);
        let folder = dropdown(folders, |i| i.1.clone(), Some(at), this, |f, i| f.parent_id = i.0.clone(), cx);
        folder.update(cx, |d, _| d.set_hint("Select folder..."));

        let protocols = vec![SessionProtocol::Ssh, SessionProtocol::Local];
        let at = index_of(&protocols, &f.protocol);
        let protocol = dropdown(protocols, |p| protocol_label(*p).into(), at, this, |f, p| f.protocol = *p, cx);

        let macs = mac_choices();
        // A value no longer offered shows (and saves as) `auto`.
        let at = macs.iter().position(|m| *m == f.ssh_macs).or(Some(0));
        let mac = dropdown(macs, |m| mac_label(m), at, this, |f, m| f.ssh_macs = (*m).to_string(), cx);

        let methods = vec![AuthMethod::Password, AuthMethod::PrivateKey];
        let at = index_of(&methods, &f.auth_method);
        let auth = dropdown(methods, |m| auth_label(*m).into(), at, this, |f, m| f.auth_method = *m, cx);

        let modes = vec![JumpHostMode::Direct, JumpHostMode::ExistingSession, JumpHostMode::CustomJumpHost];
        let at = index_of(&modes, &f.jump_host_mode);
        let jump_mode = dropdown(modes, |m| jump_mode_label(*m).into(), at, this, |f, m| f.jump_host_mode = *m, cx);

        let jumps = f.jump_session_choices(m);
        let at = jumps.iter().position(|(id, _)| Some(id) == f.jump_session_id.as_ref());
        let hint = if jumps.is_empty() { "No other SSH sessions available" } else { "Select Jump Host session..." };
        let jump_session = dropdown(jumps, |j| j.1.clone(), at, this, |f, j| f.jump_session_id = Some(j.0.clone()), cx);
        jump_session.update(cx, |d, _| d.set_hint(hint));

        let tunnels = vec![TunnelMode::Multiplexed, TunnelMode::LegacyInteractive];
        let at = index_of(&tunnels, &f.tunnel_mode);
        let tunnel = dropdown(tunnels, |t| tunnel_mode_label(*t).into(), at, this, |f, t| f.tunnel_mode = *t, cx);

        Dropdowns { folder, protocol, mac, auth, jump_mode, jump_session, tunnel }
    }
}

/// The dialog's content: everything below the draggable title bar.
pub struct PropertiesDialog {
    sessions: Arc<Mutex<SessionManager>>,
    /// Choices, ids and switches; the texts live in `inputs` until a save.
    form: PropertiesForm,
    inputs: Inputs,
    dropdowns: Dropdowns,
    category: Category,
    error: Option<String>,
    obscure_password: bool,
    focus: FocusHandle,
    /// The categories: one stop, with ↑/↓ to choose.
    tree_focus: FocusHandle,
    /// The scrolled page of the category.
    page_focus: FocusHandle,
    page_scroll: ScrollHandle,
    on_saved: OnSaved,
}

impl PropertiesDialog {
    /// `SessionPropertiesDialog.show`: `profile` is the session to edit,
    /// `None` for a new one in `parent`. The barrier does not dismiss it
    /// (`barrierDismissible: false`). `None` when `profile` names no session.
    pub fn open_for(
        sessions: Arc<Mutex<SessionManager>>,
        profile: Option<String>,
        parent: Option<String>,
        on_saved: impl Fn(SessionProfile, bool, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<PropertiesDialog>> {
        let form = {
            let m = lock(&sessions);
            match &profile {
                Some(id) => PropertiesForm::from_profile(m.session(id)?),
                None => PropertiesForm::new_session(parent),
            }
        };
        let title = match &profile {
            None => "Properties of New Session".to_string(),
            Some(_) => format!("Properties of {}", form.name),
        };
        let on_saved: OnSaved = Rc::new(on_saved);
        let content = cx.new(|cx| {
            let this = cx.entity().downgrade();
            let inputs = Inputs::new(&form, window, cx);
            let dropdowns = Dropdowns::new(&form, &lock(&sessions), &this, cx);
            PropertiesDialog {
                sessions,
                form,
                inputs,
                dropdowns,
                category: Category::Connection,
                error: None,
                obscure_password: true,
                focus: cx.focus_handle(),
                tree_focus: cx.focus_handle().tab_stop(true),
                page_focus: cx.focus_handle(),
                page_scroll: ScrollHandle::new(),
                on_saved,
            }
        });
        let dialog = cx.new(|cx| {
            DraggableDialog::new(title, content.clone(), window, cx)
                .icon(IconName::SettingsEthernet, None)
                .min_size(700.0, 520.0)
                .max_size(840.0, 640.0)
                // Dart draws this dialog's card itself, with rounder corners.
                .corner_radius(10.0)
        });
        let focus = dialog.read(cx).focus_handle();
        let options = ModalOptions { dismiss_on_barrier: false, ..Default::default() };
        open_modal_with(window, cx, dialog, focus, options);
        Some(content)
    }

    /// `_validateAndSave`, then the caller's `createSession` /
    /// `updateSession`. A failed write keeps the dialog open with a toast,
    /// except a storage problem, which the Sessions window reports.
    fn save(&mut self, connect: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.inputs.read_into(&mut self.form, cx);
        let sessions = self.sessions.clone();
        let mut m = lock(&sessions);
        let profile = match self.form.validate(&m) {
            Ok(p) => p,
            Err(errors) => {
                self.error = errors.into_iter().next().map(|e| e.message);
                cx.notify();
                return;
            }
        };
        let written = match self.form.id {
            None => m.create_session(profile.clone()).map(|_| ()),
            Some(_) => m.update_session(profile.clone()),
        };
        drop(m);
        // A storage problem (the sessions folder took part of the change, or
        // none) is `storage_warning`, which the Sessions window shows as a
        // line: the dialog closes, as in Dart. Anything else is a toast and
        // the dialog stays.
        if let Err(e) = &written
            && !matches!(e, nexus_core::sessions::SessionsError::Storage(_))
        {
            if let Some(Some(root)) = window.root::<Root>() {
                let text: SharedString = format!("Cannot save the session: {e}").into();
                root.update(cx, |root, cx| root.show_toast(text, ToastKind::Error, Duration::from_secs(4), cx));
            }
            cx.notify();
            return;
        }
        close_modal(window, cx);
        // Nothing is connected after a refused save: it would be the
        // session as it is on disk (or none, for a new one), and the
        // Sessions window has to stay open to show why.
        (self.on_saved)(profile, connect && written.is_ok(), window, cx);
    }

    /// For the tests of the dialogs that open this one: types a name and
    /// presses OK.
    #[cfg(test)]
    pub(crate) fn rename_and_save(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = name.to_string();
        self.inputs.name.update(cx, |state, cx| state.set_value(name, window, cx));
        self.save(false, window, cx);
    }

    /// Dart "Add link": a row named `Web`, or `Link N` after the first. The
    /// other rows keep their fields, with whatever is typed in them.
    fn add_web_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inputs.read_into(&mut self.form, cx);
        self.form.add_web_link();
        let index = self.form.web_links.len() - 1;
        let row = WebLinkInputs::new(&self.form.web_links[index], index, window, cx);
        self.inputs.web_links.push(row);
        cx.notify();
    }

    /// A row's remove button. The rows below move up, and the one that is
    /// first now takes the first row's hint.
    fn remove_web_link(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.inputs.web_links.len() {
            return;
        }
        self.inputs.read_into(&mut self.form, cx);
        self.form.remove_web_link(index);
        self.inputs.web_links.remove(index);
        // The button that was pressed is gone.
        let next = match self.inputs.web_links.get(index).or(self.inputs.web_links.last()) {
            Some(row) => row.name.read(cx).focus_handle(cx),
            None => self.focus.clone(),
        };
        window.focus(&next, cx);
        if index == 0
            && let Some(first) = self.inputs.web_links.first()
        {
            first.url.update(cx, |state, cx| state.set_placeholder(web_url_hint(0), window, cx));
        }
        cx.notify();
    }

    fn set_check(&mut self, apply: fn(&mut PropertiesForm, bool), value: bool, cx: &mut Context<Self>) {
        apply(&mut self.form, value);
        cx.notify();
    }

    fn show_category(&mut self, category: Category, cx: &mut Context<Self>) {
        self.category = category;
        self.page_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn on_tree_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let at = Category::ALL.iter().position(|c| *c == self.category).unwrap_or(0);
        let next = match e.keystroke.key.as_str() {
            _ if e.keystroke.modifiers.modified() => return,
            "up" => at.saturating_sub(1),
            "down" => (at + 1).min(Category::ALL.len() - 1),
            _ => return,
        };
        self.show_category(Category::ALL[next], cx);
        cx.stop_propagation();
    }
}

impl Focusable for PropertiesDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The field label: 12 px `textSecondary` in a fixed-width box.
fn label(text: &'static str, width: f32, p: &AppPalette) -> Div {
    div().w(px(width)).flex_shrink_0().text_size(px(12.0)).text_color(p.text.hsla()).child(text)
}

/// `_buildSectionHeader`.
fn section(title: &'static str, p: &AppPalette) -> Div {
    div().pb(px(8.0)).text_size(px(12.0)).font_weight(FontWeight::BOLD).text_color(p.primary.hsla()).child(title)
}

fn gap(height: f32) -> Div {
    div().h(px(height)).flex_shrink_0()
}

/// `isDense` with `contentPadding` 10 x 8 and 12 px text.
fn input(state: &Entity<InputState>) -> TextField {
    text_field(state).padding(10.0, 8.0).text_size(12.0)
}

/// `_buildTextField`: the label, then the field at `width` or filling the row.
fn field_row(text: &'static str, state: &Entity<InputState>, width: Option<f32>, label_width: f32, p: &AppPalette) -> Div {
    let field = match width {
        Some(w) => div().w(px(w)).flex_shrink_0().child(input(state)),
        None => div().flex_1().min_w_0().child(input(state)),
    };
    div().flex().flex_row().items_center().child(label(text, label_width, p)).child(field)
}

fn dropdown_row(text: &'static str, view: impl Into<AnyView>, label_width: f32, p: &AppPalette) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .child(label(text, label_width, p))
        .child(div().flex_1().min_w_0().child(view.into()))
}

/// A multi-line field in the outline of [`input`].
fn area(state: &Entity<TextareaState>, mono: bool, window: &Window, cx: &App) -> Div {
    let p = cx.global::<Theme>().palette();
    let handle = state.read(cx).focus_handle(cx);
    let focused = handle.contains_focused(window, cx);
    div()
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(4.0))
        .border(px(1.5))
        .border_color(if focused { p.primary } else { p.input_outline() }.hsla())
        .text_size(px(12.0))
        .when(mono, |d| d.font_family(crate::theme::MESSAGE_MONO))
        .child(Textarea::new(state).appearance(false).bordered(false))
        .child(reveal_mark(&handle))
}

impl PropertiesDialog {
    /// `CheckboxListTile` (dense, leading box): the title toggles too.
    fn check_tile(
        &self,
        id: &'static str,
        title: &'static str,
        checked: bool,
        apply: fn(&mut PropertiesForm, bool),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.global::<Theme>().palette();
        let this = cx.entity().downgrade();
        let box_this = this.clone();
        div()
            .id(SharedString::from(format!("{id}-tile")))
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| {
                let _ = this.update(cx, |d, cx| d.set_check(apply, !checked, cx));
            })
            .child(checkbox(id, checked).on_change(move |value, _, cx| {
                let _ = box_this.update(cx, |d, cx| d.set_check(apply, value, cx));
            }))
            .child(div().ml(px(16.0)).flex_1().text_size(px(12.0)).text_color(p.primary_text().hsla()).child(title))
            .into_any_element()
    }

    /// `_buildCategoryTree` / `_buildCategoryItem`.
    fn render_category_tree(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.global::<Theme>().palette();
        let focused = self.tree_focus.is_focused(window);
        let items: Vec<AnyElement> = Category::ALL
            .into_iter()
            .map(|c| {
                let selected = self.category == c;
                let icon = match c {
                    Category::Connection => IconName::Cable,
                    Category::Authentication => IconName::LockOutline,
                    Category::Tunneling => IconName::AltRoute,
                    Category::Appearance => IconName::PaletteOutlined,
                    Category::Logging => IconName::DescriptionOutlined,
                };
                let color = if selected { p.primary } else { p.text };
                div()
                    .id(SharedString::from(format!("category-{}", c.label())))
                    .mx(px(6.0))
                    .my(px(2.0))
                    .pl(px(8.0 + c.indent()))
                    .pr(px(8.0))
                    .py(px(6.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(p.primary.with_alpha(if !selected { 0.0 } else if focused { 1.0 } else { 0.4 }).hsla())
                    .when(selected, |d| d.bg(p.primary.with_alpha(0.15).hsla()))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show_category(c, cx)))
                    .child(svg().path(icon.path()).size(px(14.0)).flex_shrink_0().text_color(color.hsla()))
                    .child(
                        div()
                            .ml(px(8.0))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.0))
                            .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .text_color(if selected { p.primary } else { p.primary_text() }.hsla())
                            .child(c.label()),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .track_focus(&self.tree_focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.on_tree_key(e, cx)))
            .w(px(190.0))
            .flex_shrink_0()
            .py(px(8.0))
            .flex()
            .flex_col()
            .bg(p.surface_secondary().hsla())
            .child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.muted_text().hsla())
                    .child("Category:"),
            )
            .children(items)
            .into_any_element()
    }

    fn not_applicable(text: &'static str, p: &AppPalette) -> AnyElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .text_color(p.text.hsla())
            .child(text)
            .into_any_element()
    }

    /// `_buildWebLinkRows`: one row per link (name, URL, remove), then
    /// "Add link".
    fn web_link_rows(&self, cx: &mut Context<Self>) -> Div {
        let p = cx.global::<Theme>().palette();
        let (text, primary) = (p.text, p.primary);
        let mut col = div().flex().flex_col();
        for (i, row) in self.inputs.web_links.iter().enumerate() {
            // `IconButton`, compact: 32 px around a 16 px icon.
            let remove = div()
                .id(SharedString::from(format!("web-link-remove-{i}")))
                .debug_selector(move || format!("web-link-remove-{i}"))
                .size(px(32.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(move |s| s.bg(text.with_alpha(0.08).hsla()))
                .tooltip(dart_tooltip("Remove link"))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.remove_web_link(i, window, cx)))
                .child(svg().path(IconName::Close.path()).size(px(16.0)).text_color(text.hsla()));
            let remove = key_stop(SharedString::from(format!("web-link-remove-{i}")), remove);
            col = col.child(
                div()
                    .pb(px(6.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(label(if i == 0 { "Web Links:" } else { "" }, LABEL_WIDTH, p))
                    .child(div().w(px(140.0)).flex_shrink_0().child(input(&row.name)))
                    .child(div().ml(px(6.0)).flex_1().min_w_0().child(input(&row.url)))
                    .child(remove),
            );
        }
        // `TextButton.icon`: 40 px high, 12 px before the icon, 16 after the
        // label, the theme's 6 px corners.
        let add = div()
            .id("web-link-add")
            .debug_selector(|| "web-link-add".to_string())
            .ml(px(LABEL_WIDTH))
            .h(px(40.0))
            .pl(px(12.0))
            .pr(px(16.0))
            .flex()
            .flex_row()
            .items_center()
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(move |s| s.bg(primary.with_alpha(0.08).hsla()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add_web_link(window, cx)))
            .child(svg().path(IconName::Add.path()).size(px(14.0)).flex_shrink_0().text_color(primary.hsla()))
            .child(
                div()
                    .ml(px(8.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(primary.hsla())
                    .child("Add link"),
            );
        col.child(div().flex().flex_row().child(key_stop("web-link-add", add)))
    }

    /// `_buildConnectionTab`.
    fn connection_page(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.global::<Theme>().palette();
        let (f, i, d) = (&self.form, &self.inputs, &self.dropdowns);
        let mut col = div()
            .flex()
            .flex_col()
            .child(section("General", p))
            .child(field_row("Name:", &i.name, None, LABEL_WIDTH, p))
            .child(gap(10.0))
            .child(dropdown_row("Folder:", d.folder.clone(), LABEL_WIDTH, p))
            .child(gap(10.0))
            .child(dropdown_row("Protocol:", d.protocol.clone(), LABEL_WIDTH, p));
        if f.protocol == SessionProtocol::Ssh {
            let web = self.check_tile(
                "web-enabled",
                "Enable Web (show WEB in Ctrl+Space to open the device web UI)",
                f.web_enabled,
                |f, v| f.web_enabled = v,
                cx,
            );
            col = col
                .child(gap(10.0))
                .child(field_row("Host:", &i.host, None, LABEL_WIDTH, p))
                .child(gap(10.0))
                .child(field_row("Port Number:", &i.port, Some(100.0), LABEL_WIDTH, p))
                .child(gap(10.0))
                .child(field_row("Fallback Host:", &i.fallback_host, None, LABEL_WIDTH, p))
                .child(gap(6.0))
                .child(web)
                .when(f.web_enabled, |c| c.child(self.web_link_rows(cx)))
                .child(gap(10.0))
                .child(dropdown_row("MAC Algorithm:", d.mac.clone(), LABEL_WIDTH, p))
                .child(gap(10.0))
                .child(field_row("Custom SSH Options:", &i.custom_ssh_options, None, LABEL_WIDTH, p));
        }
        let reconnect = self.check_tile(
            "auto-reconnect",
            "Reconnect automatically if connection is terminated unexpectedly",
            f.auto_reconnect,
            |f, v| f.auto_reconnect = v,
            cx,
        );
        col = col
            .child(gap(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .child(label("Description:", LABEL_WIDTH, p))
                    .child(div().flex_1().min_w_0().child(area(&i.description, false, window, cx))),
            )
            .child(gap(16.0))
            .child(section("Reconnect", p))
            .child(reconnect);
        if f.auto_reconnect {
            col = col.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(field_row("Interval (sec):", &i.reconnect_interval, Some(80.0), LABEL_WIDTH, p))
                    .child(div().w(px(24.0)).flex_shrink_0())
                    .child(field_row("Limit (min, 0=unlimited):", &i.reconnect_limit, Some(80.0), LABEL_WIDTH, p)),
            );
        }
        col.into_any_element()
    }

    /// `_buildAuthenticationTab`.
    fn authentication_page(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.global::<Theme>().palette();
        if self.form.protocol == SessionProtocol::Local {
            return Self::not_applicable("Local shell inherits current user permissions. No authentication required.", p);
        }
        let i = &self.inputs;
        let mut col = div()
            .flex()
            .flex_col()
            .child(section("Authentication", p))
            .child(field_row("User Name:", &i.username, None, LABEL_WIDTH, p))
            .child(gap(10.0))
            .child(dropdown_row("Method:", self.dropdowns.auth.clone(), LABEL_WIDTH, p))
            .child(gap(10.0));
        if self.form.auth_method == AuthMethod::Password {
            let icon = if self.obscure_password { IconName::VisibilityOff } else { IconName::Visibility };
            let toggle = div()
                .id("password-visibility")
                .ml(px(8.0))
                .flex_shrink_0()
                .cursor_pointer()
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.obscure_password = !this.obscure_password;
                    let masked = this.obscure_password;
                    this.inputs.password.update(cx, |s, cx| s.set_masked(masked, window, cx));
                    cx.notify();
                }))
                .child(svg().path(icon.path()).size(px(16.0)).text_color(p.text.hsla()));
            col = col.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(label("Password:", LABEL_WIDTH, p))
                    .child(div().flex_1().min_w_0().child(input(&i.password).suffix(key_stop("password-visibility", toggle)))),
            );
        } else {
            col = col
                .child(field_row("Key Path:", &i.key_path, None, LABEL_WIDTH, p))
                .child(gap(10.0))
                .child(field_row("Passphrase:", &i.key_passphrase, None, LABEL_WIDTH, p));
        }
        col.child(gap(16.0))
            .child(section("Login Scripts (Commands after connect)", p))
            .child(gap(6.0))
            .child(area(&i.login_script, true, window, cx))
            .into_any_element()
    }

    /// `_buildTunnelingTab`.
    fn tunneling_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.global::<Theme>().palette();
        if self.form.protocol == SessionProtocol::Local {
            return Self::not_applicable("Tunneling / Jump Host is not applicable for Local Shell.", p);
        }
        let (i, d, w) = (&self.inputs, &self.dropdowns, TUNNEL_LABEL_WIDTH);
        let mut col = div()
            .flex()
            .flex_col()
            .child(section("SSH Tunneling / Jump Host", p))
            .child(dropdown_row("Connection Mode:", d.jump_mode.clone(), w, p))
            .child(gap(14.0));
        match self.form.jump_host_mode {
            JumpHostMode::ExistingSession => {
                col = col.child(dropdown_row("Jump Session:", d.jump_session.clone(), w, p));
            }
            JumpHostMode::CustomJumpHost => {
                col = col
                    .child(field_row("Jump Host:", &i.jump_host, None, w, p))
                    .child(gap(10.0))
                    .child(field_row("Jump Port:", &i.jump_port, Some(80.0), w, p))
                    .child(gap(10.0))
                    .child(field_row("Fallback Host:", &i.jump_fallback, None, w, p))
                    .child(gap(10.0))
                    .child(field_row("Username:", &i.jump_username, None, w, p))
                    .child(gap(10.0))
                    .child(field_row("Password:", &i.jump_password, None, w, p));
            }
            JumpHostMode::Direct => {}
        }
        col.child(gap(16.0))
            .child(section("Multiplexing Mode", p))
            .child(dropdown_row("Tunnel Mode:", d.tunnel.clone(), w, p))
            .into_any_element()
    }

    /// `_buildAppearanceTab`.
    fn appearance_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.global::<Theme>().palette();
        div()
            .flex()
            .flex_col()
            .child(section("Terminal Font & Buffer", p))
            .child(field_row("Custom Font Size:", &self.inputs.font_size, None, LABEL_WIDTH, p))
            .child(gap(10.0))
            .child(field_row("Scrollback Lines:", &self.inputs.scrollback, None, LABEL_WIDTH, p))
            .into_any_element()
    }

    /// `_buildLoggingTab`.
    fn logging_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.global::<Theme>().palette();
        let tile = self.check_tile(
            "session-logging",
            "Automatically log terminal session output to file upon connection",
            self.form.enable_session_logging,
            |f, v| f.enable_session_logging = v,
            cx,
        );
        div().flex().flex_col().child(section("Session Logging", p)).child(tile).into_any_element()
    }

    /// `_buildActionButtons`: three `AppDialogButton`s filling the column,
    /// OK as the primary one.
    fn render_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.global::<Theme>().palette();
        let ok = cx.entity();
        let connect = ok.clone();
        div()
            .w(px(115.0))
            .flex_shrink_0()
            .px(px(10.0))
            .py(px(16.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .bg(p.surface_secondary().hsla())
            .child(
                app_button("properties-ok", "OK", move |window, cx| ok.update(cx, |d, cx| d.save(false, window, cx)))
                    .primary()
                    .expand(),
            )
            // Connect saves, then the Sessions dialog connects
            // (`result.connectNow`).
            .child(
                app_button("properties-connect", "Connect", move |window, cx| {
                    connect.update(cx, |d, cx| d.save(true, window, cx));
                })
                .expand(),
            )
            .child(app_button("properties-cancel", "Cancel", close_modal).expand())
            .into_any_element()
    }
}

impl Render for PropertiesDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.category {
            Category::Connection => self.connection_page(window, cx),
            Category::Authentication => self.authentication_page(window, cx),
            Category::Tunneling => self.tunneling_page(cx),
            Category::Appearance => self.appearance_page(cx),
            Category::Logging => self.logging_page(cx),
        };
        let tree = self.render_category_tree(window, cx);
        let actions = self.render_actions(cx);
        let p = cx.global::<Theme>().palette();
        let divider = || div().w(px(1.0)).flex_shrink_0().bg(p.input_border.hsla());
        let error = self.error.clone().map(|message| {
            div()
                .w_full()
                .flex_shrink_0()
                .px(px(16.0))
                .py(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .bg(p.error.with_alpha(0.15).hsla())
                .child(svg().path(IconName::ErrorOutline.path()).size(px(16.0)).flex_shrink_0().text_color(p.error.hsla()))
                .child(div().ml(px(8.0)).flex_1().text_size(px(12.0)).text_color(p.error.hsla()).child(message))
        });
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .children(error)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(tree)
                    .child(divider())
                    .child(
                        div()
                            .id("properties-page")
                            .track_focus(&self.page_focus)
                            .track_scroll(&self.page_scroll)
                            .flex_1()
                            .min_w_0()
                            .p(px(16.0))
                            .overflow_y_scroll()
                            .child(page),
                    )
                    .child(reveal_in(&self.page_focus, &self.page_scroll))
                    .child(divider())
                    .child(actions),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::root::test_support::{modal_count, press_and_release, root_window, top_modal};
    use gpui::{TestAppContext, VisualTestContext};
    use nexus_core::sessions::model::WebLink;
    use std::cell::RefCell;

    type Saved = Rc<RefCell<Vec<(String, bool)>>>;

    fn open(
        root: &Entity<Root>,
        profile: Option<String>,
        parent: Option<String>,
        cx: &mut VisualTestContext,
    ) -> (Arc<Mutex<SessionManager>>, Entity<PropertiesDialog>, Saved) {
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let saved: Saved = Rc::default();
        let log = saved.clone();
        let s = sessions.clone();
        let dialog = cx
            .update(|window, cx| {
                PropertiesDialog::open_for(
                    s,
                    profile,
                    parent,
                    move |p, connect, _, _| log.borrow_mut().push((p.id, connect)),
                    window,
                    cx,
                )
            })
            .expect("dialog");
        cx.run_until_parked();
        (sessions, dialog, saved)
    }

    fn set(state: &Entity<InputState>, text: &str, cx: &mut VisualTestContext) {
        let text = text.to_string();
        cx.update(|window, cx| state.update(cx, |s, cx| s.set_value(text, window, cx)));
    }

    fn links(rows: &[(&str, &str)]) -> Vec<WebLink> {
        rows.iter().map(|(name, url)| WebLink { name: name.to_string(), url: url.to_string() }).collect()
    }

    fn texts(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter().map(|(name, url)| (name.to_string(), url.to_string())).collect()
    }

    /// The Dart test's session `s1`, web enabled, with `rows` as its links,
    /// in the Properties dialog.
    fn open_web(
        root: &Entity<Root>,
        rows: &[(&str, &str)],
        cx: &mut VisualTestContext,
    ) -> (Arc<Mutex<SessionManager>>, Entity<PropertiesDialog>) {
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let mut p = SessionProfile::new("s1".into(), "APP08".into(), chrono::Local::now().naive_local());
        p.protocol = SessionProtocol::Ssh;
        p.host = "10.42.51.101".into();
        p.web_enabled = true;
        p.web_links = links(rows);
        lock(&sessions).create_session(p).unwrap();
        let (sessions, dialog, _) = open(root, Some("s1".into()), None, cx);
        (sessions, dialog)
    }

    /// The name and URL of every row on screen.
    fn row_texts(dialog: &Entity<PropertiesDialog>, cx: &mut VisualTestContext) -> Vec<(String, String)> {
        dialog.read_with(cx, |d, cx| {
            d.inputs
                .web_links
                .iter()
                .map(|r| (r.name.read(cx).value().to_string(), r.url.read(cx).value().to_string()))
                .collect()
        })
    }

    fn saved_links(sessions: &Arc<Mutex<SessionManager>>) -> Vec<WebLink> {
        lock(sessions).session("s1").expect("the session").web_links.clone()
    }

    fn press(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is on screen")).center();
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn press_ok(dialog: &Entity<PropertiesDialog>, cx: &mut VisualTestContext) {
        dialog.update_in(cx, |d, window, cx| d.save(false, window, cx));
        cx.run_until_parked();
    }

    // session_properties_web_links_test.dart: 'existing links load as rows
    // and save back in order'
    #[gpui::test]
    fn existing_links_load_as_rows_and_save_back_in_order(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let both = [("Elasticsearch", "https://127.0.0.1:9200"), ("Kibana", "http://127.0.0.1:5601")];
        let (sessions, dialog) = open_web(&root, &both, cx);
        assert_eq!(row_texts(&dialog, cx), texts(&both));
        press_ok(&dialog, cx);
        assert_eq!(modal_count(&root, cx), 0);
        assert_eq!(saved_links(&sessions), links(&both));
    }

    // 'Add link appends a row; remove deletes it'
    #[gpui::test]
    fn add_link_appends_a_row_and_remove_deletes_it(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (sessions, dialog) = open_web(&root, &[("Elasticsearch", "https://127.0.0.1:9200")], cx);
        press("web-link-add", cx);
        assert_eq!(row_texts(&dialog, cx)[1], ("Link 2".to_string(), String::new()));
        let url = dialog.read_with(cx, |d, _| d.inputs.web_links[1].url.clone());
        set(&url, " http://127.0.0.1:5601 ", cx);
        cx.run_until_parked();

        press("web-link-remove-0", cx);
        assert_eq!(row_texts(&dialog, cx), texts(&[("Link 2", " http://127.0.0.1:5601 ")]));
        press_ok(&dialog, cx);
        assert_eq!(saved_links(&sessions), links(&[("Link 2", "http://127.0.0.1:5601")]));
    }

    // 'a session without links starts with one Web row'
    #[gpui::test]
    fn a_session_without_links_starts_with_one_web_row(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, dialog) = open_web(&root, &[], cx);
        assert_eq!(row_texts(&dialog, cx), texts(&[("Web", "")]));
        assert!(cx.debug_bounds("web-link-remove-0").is_some(), "the row is on screen");
    }

    // 'blank URL rows are dropped and a blank name becomes Web'
    #[gpui::test]
    fn blank_url_rows_are_dropped_and_a_blank_name_becomes_web(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (sessions, dialog) = open_web(&root, &[("Elasticsearch", "https://127.0.0.1:9200")], cx);
        press("web-link-add", cx);
        let name = dialog.read_with(cx, |d, _| d.inputs.web_links[0].name.clone());
        set(&name, "  ", cx);
        press_ok(&dialog, cx);
        assert_eq!(saved_links(&sessions), links(&[("Web", "https://127.0.0.1:9200")]));
    }

    // 'an invalid URL blocks saving with its link name'
    #[gpui::test]
    fn an_invalid_url_blocks_saving_with_its_link_name(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (sessions, dialog) = open_web(&root, &[("Kibana", "http://")], cx);
        press_ok(&dialog, cx);
        assert_eq!(modal_count(&root, cx), 1, "still open");
        assert_eq!(
            dialog.read_with(cx, |d, _| d.error.clone()).as_deref(),
            Some("Web link \"Kibana\" is not a valid address.")
        );
        assert_eq!(saved_links(&sessions), links(&[("Kibana", "http://")]), "nothing was saved");
    }

    #[gpui::test]
    fn adding_and_removing_rows_keeps_the_other_rows_text(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, dialog) = open_web(&root, &[("A", "a.example"), ("B", "b.example"), ("C", "c.example")], cx);
        // Typed, and not saved yet.
        let (b_name, c_url) =
            dialog.read_with(cx, |d, _| (d.inputs.web_links[1].name.clone(), d.inputs.web_links[2].url.clone()));
        set(&b_name, "B2", cx);
        set(&c_url, "c2.example", cx);

        dialog.update_in(cx, |d, window, cx| d.add_web_link(window, cx));
        assert_eq!(
            row_texts(&dialog, cx),
            texts(&[("A", "a.example"), ("B2", "b.example"), ("C", "c2.example"), ("Link 4", "")])
        );
        dialog.update_in(cx, |d, window, cx| d.remove_web_link(0, window, cx));
        assert_eq!(row_texts(&dialog, cx), texts(&[("B2", "b.example"), ("C", "c2.example"), ("Link 4", "")]));
        // The same fields, not new ones: a cursor in one of them stays there.
        assert_eq!(dialog.read_with(cx, |d, _| d.inputs.web_links[0].name.clone()), b_name);
        // Only the first row may be left empty, and its hint says so.
        let hints: Vec<String> = dialog.read_with(cx, |d, cx| {
            d.inputs.web_links.iter().map(|r| r.url.read(cx).presentation().placeholder().to_string()).collect()
        });
        assert_eq!(hints, [web_url_hint(0), web_url_hint(1), web_url_hint(1)]);
        assert!(web_url_hint(0).ends_with("empty = https://<Host>)") && !web_url_hint(1).contains("empty"));

        dialog.update_in(cx, |d, window, cx| d.remove_web_link(9, window, cx));
        assert_eq!(row_texts(&dialog, cx).len(), 3, "an index past the end is ignored");
        assert_eq!(dialog.read_with(cx, |d, _| d.form.web_links.len()), 3, "the form follows the rows");
    }

    #[gpui::test]
    fn the_first_added_row_is_web_and_the_next_link_2(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (sessions, dialog) = open_web(&root, &[("Only", "only.example")], cx);
        press("web-link-remove-0", cx);
        assert!(row_texts(&dialog, cx).is_empty());
        assert!(cx.debug_bounds("web-link-remove-0").is_none());
        press("web-link-add", cx);
        press("web-link-add", cx);
        assert_eq!(row_texts(&dialog, cx), texts(&[("Web", ""), ("Link 2", "")]));
        press_ok(&dialog, cx);
        assert!(saved_links(&sessions).is_empty(), "rows without a URL are not links");
    }

    /// Review Focus 4, on screen.
    #[gpui::test]
    fn a_taken_name_keeps_the_dialog_open_with_darts_message(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (sessions, dialog, saved) = open(&root, None, None, cx);
        let before = lock(&sessions).sessions().len();
        let (name, host) = dialog.read_with(cx, |d, _| (d.inputs.name.clone(), d.inputs.host.clone()));
        // LOCAL is the seeded session at the root.
        set(&name, "local", cx);
        set(&host, "10.0.0.9", cx);
        press_ok(&dialog, cx);
        assert_eq!(modal_count(&root, cx), 1, "still open");
        assert_eq!(
            dialog.read_with(cx, |d, _| d.error.clone()).as_deref(),
            Some("\"local\" already exists in this folder.")
        );
        assert!(saved.borrow().is_empty());
        assert_eq!(lock(&sessions).sessions().len(), before);

        set(&name, "local2", cx);
        press_ok(&dialog, cx);
        assert_eq!(modal_count(&root, cx), 0);
        assert_eq!(saved.borrow().len(), 1);
    }

    // The card and `_buildActionButtons`.
    #[gpui::test]
    fn the_card_has_darts_corners_and_the_shared_buttons(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, _dialog, saved) = open(&root, None, None, cx);
        let frame = top_modal::<DraggableDialog>(&root, cx).expect("the frame");
        assert_eq!(frame.read_with(cx, |d, _| d.radius()), 10.0);
        // `AppDialogButton(expand: true)`: each fills the 115 px column
        // inside its 10 px padding.
        for selector in ["properties-ok", "properties-connect", "properties-cancel"] {
            let width = f32::from(cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector}")).size.width);
            assert_eq!(width, 95.0, "{selector}");
        }
        press("properties-cancel", cx);
        assert_eq!(modal_count(&root, cx), 0);
        assert!(saved.borrow().is_empty());
    }

    #[gpui::test]
    fn ok_saves_and_closes(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (sessions, dialog, saved) = open(&root, None, None, cx);
        assert_eq!(modal_count(&root, cx), 1);
        let (name, host) = dialog.read_with(cx, |d, _| (d.inputs.name.clone(), d.inputs.host.clone()));
        set(&name, "Box", cx);
        set(&host, "10.0.0.9", cx);
        dialog.update_in(cx, |d, window, cx| d.save(false, window, cx));
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
        let m = lock(&sessions);
        let stored = m.sessions().iter().find(|s| s.name == "Box").expect("saved");
        assert_eq!(stored.host, "10.0.0.9");
        assert_eq!(*saved.borrow(), vec![(stored.id.clone(), false)]);
    }

    /// Dart closes Properties and lets the Sessions window show the storage
    /// warning; the change that was not saved is not a toast.
    #[gpui::test]
    fn a_storage_problem_closes_the_dialog_without_a_toast(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let mut web = nexus_core::sessions::model::SessionProfile::new(
            "sess_web".into(),
            "web01".into(),
            chrono::Local::now().naive_local(),
        );
        web.protocol = SessionProtocol::Ssh;
        web.host = "web01.example".into();
        lock(&sessions).create_session(web).unwrap();
        let file = lock(&sessions).storage_folder().join("web01.nxsh");
        let text = std::fs::read_to_string(&file).unwrap().replacen("web01.example", "web01.outside", 1);
        std::fs::write(&file, text).unwrap();

        let (_, dialog, saved) = open(&root, Some("sess_web".into()), None, cx);
        dialog.update_in(cx, |d, window, cx| d.rename_and_save("web02", window, cx));
        cx.run_until_parked();

        assert_eq!(modal_count(&root, cx), 0, "the dialog closed");
        assert_eq!(saved.borrow().len(), 1, "the Sessions window is told, so it shows the warning line");
        assert!(root.read_with(cx, |r, _| r.toast_text().is_none()), "not a toast");
        assert_eq!(lock(&sessions).session("sess_web").unwrap().name, "web01", "what is on disk");
    }

    /// Connect after a save the folder refused would open what is on disk,
    /// or nothing at all for a new session, and hide the warning line.
    #[gpui::test]
    fn a_refused_save_does_not_connect(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let mut web = nexus_core::sessions::model::SessionProfile::new(
            "sess_web".into(),
            "web01".into(),
            chrono::Local::now().naive_local(),
        );
        web.protocol = SessionProtocol::Ssh;
        web.host = "web01.example".into();
        lock(&sessions).create_session(web).unwrap();
        let file = lock(&sessions).storage_folder().join("web01.nxsh");
        let text = std::fs::read_to_string(&file).unwrap().replacen("web01.example", "web01.outside", 1);
        std::fs::write(&file, text).unwrap();

        let (_, dialog, saved) = open(&root, Some("sess_web".into()), None, cx);
        let name = dialog.read_with(cx, |d, _| d.inputs.name.clone());
        set(&name, "web02", cx);
        dialog.update_in(cx, |d, window, cx| d.save(true, window, cx));
        cx.run_until_parked();

        assert_eq!(*saved.borrow(), vec![("sess_web".to_string(), false)], "told, but not to connect");
    }

    #[gpui::test]
    fn the_ok_button_saves(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (sessions, dialog, _) = open(&root, None, None, cx);
        let host = dialog.read_with(cx, |d, _| d.inputs.host.clone());
        set(&host, "h.example", cx);
        let before = lock(&sessions).sessions().len();
        let ok = cx.debug_bounds("properties-ok").expect("OK button").center();
        cx.simulate_click(ok, gpui::Modifiers::default());
        assert_eq!(modal_count(&root, cx), 0);
        assert_eq!(lock(&sessions).sessions().len(), before + 1);
    }

    #[gpui::test]
    fn an_invalid_form_shows_the_dart_message_and_stays_open(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (sessions, dialog, saved) = open(&root, None, None, cx);
        let before = lock(&sessions).sessions().len();
        dialog.update_in(cx, |d, window, cx| d.save(false, window, cx));
        assert_eq!(dialog.read_with(cx, |d, _| d.error.clone()).as_deref(), Some("Host cannot be empty for SSH session."));
        assert_eq!(modal_count(&root, cx), 1);
        assert_eq!(lock(&sessions).sessions().len(), before);
        assert!(saved.borrow().is_empty());
    }

    #[gpui::test]
    fn connect_saves_and_reports_connect(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, dialog, saved) = open(&root, None, None, cx);
        dialog.update_in(cx, |d, window, cx| {
            d.form.protocol = SessionProtocol::Local;
            d.save(true, window, cx);
        });
        assert_eq!(saved.borrow().len(), 1);
        assert!(saved.borrow()[0].1);
        assert_eq!(modal_count(&root, cx), 0);
    }

    #[gpui::test]
    fn editing_updates_in_place_and_cancel_discards(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let id = lock(&sessions).sessions()[0].id.clone();
        let count = lock(&sessions).sessions().len();

        let (_, dialog, _) = open(&root, Some(id.clone()), None, cx);
        let name = dialog.read_with(cx, |d, _| d.inputs.name.clone());
        set(&name, "Renamed", cx);
        let cancel = cx.debug_bounds("properties-cancel").expect("Cancel").center();
        cx.simulate_click(cancel, gpui::Modifiers::default());
        assert_eq!(modal_count(&root, cx), 0);
        assert_ne!(lock(&sessions).session(&id).unwrap().name, "Renamed");

        let (_, dialog, _) = open(&root, Some(id.clone()), None, cx);
        let name = dialog.read_with(cx, |d, _| d.inputs.name.clone());
        set(&name, "Renamed", cx);
        dialog.update_in(cx, |d, window, cx| d.save(false, window, cx));
        assert_eq!(lock(&sessions).session(&id).unwrap().name, "Renamed");
        assert_eq!(lock(&sessions).sessions().len(), count);
    }

    #[gpui::test]
    fn a_new_session_goes_into_the_given_folder(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let folder = lock(&sessions).create_folder(None, "Lab", "").unwrap();
        let (_, dialog, saved) = open(&root, None, Some(folder.id.clone()), cx);
        dialog.update_in(cx, |d, window, cx| {
            d.form.protocol = SessionProtocol::Local;
            d.save(false, window, cx);
        });
        let id = saved.borrow()[0].0.clone();
        assert_eq!(lock(&sessions).session(&id).unwrap().parent_id.as_deref(), Some(folder.id.as_str()));
    }

    #[gpui::test]
    fn every_page_renders_for_ssh_and_local(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, dialog, _) = open(&root, None, None, cx);
        for protocol in [SessionProtocol::Ssh, SessionProtocol::Local] {
            for category in Category::ALL {
                dialog.update(cx, |d, cx| {
                    d.form.protocol = protocol;
                    d.form.web_enabled = true;
                    d.form.auto_reconnect = true;
                    d.form.jump_host_mode = JumpHostMode::CustomJumpHost;
                    d.category = category;
                    cx.notify();
                });
                cx.run_until_parked();
            }
        }
        assert!(cx.debug_bounds("properties-ok").is_some());
        assert!(cx.debug_bounds("properties-connect").is_some(), "Connect shows now that it opens a tab");
    }

    #[gpui::test]
    fn a_dropdown_pick_updates_the_form(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, dialog, _) = open(&root, None, None, cx);
        let protocol = dialog.read_with(cx, |d, _| d.dropdowns.protocol.clone());
        protocol.update_in(cx, |d, window, cx| d.open(window, cx));
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 2);
        cx.simulate_keystrokes("down enter");
        assert_eq!(modal_count(&root, cx), 1);
        assert_eq!(dialog.read_with(cx, |d, _| d.form.protocol), SessionProtocol::Local);
    }

    fn focus_on(state: &Entity<InputState>, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            let focus = state.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
    }

    fn has_keyboard(state: &Entity<InputState>, cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| state.read(cx).focus_handle(cx).is_focused(window))
    }

    fn value(state: &Entity<InputState>, cx: &mut VisualTestContext) -> String {
        state.read_with(cx, |s, _| s.value().to_string())
    }

    /// Title bar → categories → the fields of the page.
    #[gpui::test]
    fn tab_reaches_the_categories_and_then_the_fields(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, dialog) = open_web(&root, &[], cx);
        cx.simulate_keystrokes("tab down");
        cx.run_until_parked();
        assert!(dialog.read_with(cx, |d, _| d.category == Category::Authentication), "Down picks the next category");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("me");
        let username = dialog.read_with(cx, |d, _| d.inputs.username.clone());
        assert_eq!(value(&username, cx), "me");
        cx.simulate_keystrokes("shift-tab up");
        cx.run_until_parked();
        assert!(dialog.read_with(cx, |d, _| d.category == Category::Connection));
    }

    #[gpui::test]
    fn a_dropdown_is_a_stop_and_opens_from_the_keyboard(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, dialog) = open_web(&root, &[], cx);
        let name = dialog.read_with(cx, |d, _| d.inputs.name.clone());
        focus_on(&name, cx);
        // Folder, then Protocol.
        cx.simulate_keystrokes("tab tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 2, "the list is open");
        cx.simulate_input("local");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 1, "the Enter that picked does not open the list again");
        assert!(dialog.read_with(cx, |d, _| d.form.protocol == SessionProtocol::Local));
        // The keyboard is back on the dropdown.
        cx.simulate_keystrokes("shift-tab shift-tab");
        assert!(has_keyboard(&name, cx));
    }

    /// Tab leaves the multi-line Description instead of indenting it.
    #[gpui::test]
    fn tab_leaves_a_multi_line_field(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, dialog) = open_web(&root, &[], cx);
        let before = dialog.read_with(cx, |d, _| d.form.auto_reconnect);
        let description = dialog.read_with(cx, |d, _| d.inputs.description.clone());
        cx.update(|window, cx| {
            let focus = description.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "space");
        assert_eq!(description.read_with(cx, |s, _| s.value().to_string()), "");
        assert_eq!(dialog.read_with(cx, |d, _| d.form.auto_reconnect), !before, "the next stop is the box under it");
        cx.simulate_keystrokes("shift-tab shift-tab");
        assert_eq!(description.read_with(cx, |s, _| s.value().to_string()), "");
        let options = dialog.read_with(cx, |d, _| d.inputs.custom_ssh_options.clone());
        assert!(has_keyboard(&options, cx));
    }

    #[gpui::test]
    fn shift_tab_from_the_title_bar_reaches_cancel(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        open_web(&root, &[], cx);
        cx.simulate_keystrokes("shift-tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 0);
    }

    #[gpui::test]
    fn tab_scrolls_the_field_it_reaches_into_view(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let rows: Vec<(&str, &str)> = (0..12).map(|_| ("Web", "https://x.example")).collect();
        let (_, dialog) = open_web(&root, &rows, cx);
        let (name, last) = dialog.read_with(cx, |d, _| (d.inputs.name.clone(), d.inputs.custom_ssh_options.clone()));
        focus_on(&name, cx);
        // "Add link" is just above the field Tab goes to.
        let in_view = |cx: &mut VisualTestContext| {
            let page = dialog.read_with(cx, |d, _| d.page_scroll.bounds());
            cx.debug_bounds("web-link-add").unwrap().bottom() <= page.bottom()
        };
        assert!(!in_view(cx), "it starts out of view");
        let mut presses = 0;
        while !has_keyboard(&last, cx) {
            cx.simulate_keystrokes("tab");
            cx.run_until_parked();
            presses += 1;
            assert!(presses < 80, "Tab reaches the last field");
        }
        assert!(in_view(cx), "the page scrolled");
    }

    /// The button that had the keyboard is gone with its row.
    #[gpui::test]
    fn removing_a_link_leaves_the_keyboard_in_the_form(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let (_, dialog) = open_web(&root, &[("A", "https://a.example"), ("B", "https://b.example")], cx);
        press("web-link-remove-1", cx);
        let name = dialog.read_with(cx, |d, _| d.inputs.web_links[0].name.clone());
        assert!(has_keyboard(&name, cx));
        press("web-link-remove-0", cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(modal_count(&root, cx), 0, "the dialog still hears Escape");
    }
}
