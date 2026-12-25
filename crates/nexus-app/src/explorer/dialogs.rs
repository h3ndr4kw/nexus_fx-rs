//! The File Explorer's dialogs for browsing: the typed path, credentials,
//! a custom SSH node, the appearance settings and the shortcut help
//! (`file_explorer_message_dialogs.dart`, `file_explorer_node_picker_dialog.dart`,
//! `file_explorer_settings_dialog.dart`, `file_explorer_help_dialog.dart`).

use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{InputEvent, InputState};
use nexus_core::files::archive::ArchiveFormat;
use nexus_core::files::{Density, ExplorerFont, IconTheme, StatusBarStyle, validate_typed_path};

use crate::assets::IconName;
use crate::explorer::model::{Prefs, columns};
use crate::explorer::page::ExplorerPage;
use crate::explorer::look::{Look, SHEET_RADIUS, row_radius};
use crate::explorer::view::{text_in, tick_size};
use crate::shell::title_bar::dart_tooltip;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::app_dialog::{AppDialogSpec, DIALOG_WIDTH, app_button, dialog_layer, dialog_shell};
use crate::widgets::dialog::{close_modal_view, open_modal};
use crate::widgets::field::text_field;
use crate::widgets::key_focus::key_stop;

/// The width of the credential and custom SSH forms.
const FORM_WIDTH: f32 = 420.0;

fn form(children: Vec<AnyElement>) -> Div {
    div().pt(px(16.0)).px(px(20.0)).pb(px(18.0)).flex().flex_col().children(children)
}

fn error_line(text: &'static str, p: &AppPalette) -> AnyElement {
    div()
        .debug_selector(|| "fe-dialog-error".to_string())
        .mt(px(6.0))
        .text_size(px(11.0))
        .text_color(p.error.hsla())
        .child(text)
        .into_any_element()
}

fn gap(height: f32) -> AnyElement {
    div().h(px(height)).flex_shrink_0().into_any_element()
}

/// The eye at the end of a password field.
fn eye(obscured: bool, p: &AppPalette, on_click: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    let eye = div()
        .id("fe-password-visibility")
        .ml(px(8.0))
        .flex_shrink_0()
        .cursor_pointer()
        .tooltip(dart_tooltip(if obscured { "Show password" } else { "Hide password" }))
        .on_click(move |_: &ClickEvent, window, cx| on_click(window, cx))
        .child(
            svg()
                .path(if obscured { IconName::VisibilityOff } else { IconName::Visibility }.path())
                .size(px(16.0))
                .text_color(p.text.hsla()),
        );
    key_stop("fe-password-visibility", eye).into_any_element()
}

/// `_displayTitle`: the explorer's dialogs name themselves in capitals and
/// are shown in title case: "DRAG & DROP TRANSFER" is "Drag & Drop
/// Transfer". A word with a small letter in it and a known acronym stay;
/// a small word after the first is all small.
pub fn display_title(title: &str) -> String {
    const ACRONYMS: [&str; 11] = ["SSH", "SFTP", "FTP", "OAM", "FE", "NM", "IP", "URL", "PCAP", "OK", "ID"];
    const SMALL: [&str; 11] = ["to", "of", "and", "with", "for", "in", "on", "the", "a", "an", "or"];
    let chars: Vec<char> = title.chars().collect();
    let mut out = String::with_capacity(title.len());
    let mut first = true;
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_alphabetic() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '\'') {
            i += 1;
        }
        let word: String = chars[start..i].iter().collect();
        let is_first = std::mem::replace(&mut first, false);
        if word.len() < 2 || word != word.to_uppercase() || ACRONYMS.contains(&word.as_str()) {
            out.push_str(&word);
            continue;
        }
        let lower = word.to_lowercase();
        if !is_first && SMALL.contains(&lower.as_str()) {
            out.push_str(&lower);
        } else {
            out.push_str(&word[..1]);
            out.push_str(&lower[1..]);
        }
    }
    out
}

// ---- the typed path ----

/// `FileExplorerPromptDialog`: one line of text, asked for.
type OnText = Rc<dyn Fn(String, &mut Window, &mut App)>;
/// The text to use, or why it will not do.
type Validator = Rc<dyn Fn(&str) -> Result<String, &'static str>>;
type OnCredentials = Rc<dyn Fn(String, String, &mut Window, &mut App)>;
type OnCustomSsh = Rc<dyn Fn(String, u16, String, String, &mut Window, &mut App)>;

/// What a prompt is for; `title` in capitals, as Dart writes it.
pub struct PromptSpec {
    pub title: &'static str,
    pub icon: IconName,
    pub label: SharedString,
    pub value: String,
}

pub struct PromptDialog {
    input: Entity<InputState>,
    title: &'static str,
    icon: IconName,
    label: SharedString,
    validate: Validator,
    error: Option<&'static str>,
    on_ok: OnText,
    _changes: Subscription,
}

impl PromptDialog {
    /// `CHANGE DIRECTORY`: a path typed instead of clicked.
    pub fn open_path(window: &mut Window, cx: &mut App, path: String, local: bool, on_ok: impl Fn(String, &mut Window, &mut App) + 'static) {
        let spec = PromptSpec { title: "CHANGE DIRECTORY", icon: IconName::EditOutlined, label: "Enter absolute path:".into(), value: path };
        let validate = move |value: &str| {
            let value = value.trim();
            if value.is_empty() {
                return Err("This field cannot be empty.");
            }
            match validate_typed_path(value, local, cfg!(windows)).err() {
                Some(error) => Err(error),
                None => Ok(value.to_string()),
            }
        };
        Self::open(window, cx, spec, validate, on_ok);
    }

    pub fn open(
        window: &mut Window,
        cx: &mut App,
        spec: PromptSpec,
        validate: impl Fn(&str) -> Result<String, &'static str> + 'static,
        on_ok: impl Fn(String, &mut Window, &mut App) + 'static,
    ) {
        let PromptSpec { title, icon, label, value } = spec;
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let focus = input.read(cx).focus_handle(cx);
        let view = cx.new(|cx| {
            let changes = cx.subscribe_in(&input, window, |this: &mut PromptDialog, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    if this.error.take().is_some() {
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                _ => {}
            });
            PromptDialog {
                input,
                title,
                icon,
                label,
                validate: Rc::new(validate),
                error: None,
                on_ok: Rc::new(on_ok),
                _changes: changes,
            }
        });
        open_modal(window, cx, view, focus);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = match (self.validate)(&self.input.read(cx).value()) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                return;
            }
        };
        self.error = None;
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
        (self.on_ok)(value, window, cx);
    }

    #[cfg(test)]
    pub(crate) fn value_for_test(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    #[cfg(test)]
    pub(crate) fn type_value(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.input.update(cx, |s, cx| s.set_value(text, window, cx));
    }

    #[cfg(test)]
    pub(crate) fn submit_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<&'static str> {
        self.submit(window, cx);
        self.error
    }
}

impl Render for PromptDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let mut rows = vec![
            div().text_size(px(12.0)).text_color(p.text.hsla()).child(self.label.clone()).into_any_element(),
            gap(8.0),
            text_field(&self.input).dialog_style().error(self.error.is_some()).padding(12.0, 10.0).text_size(13.0).into_any_element(),
        ];
        if let Some(error) = self.error {
            rows.push(error_line(error, p));
        }
        let view: AnyView = cx.entity().into();
        let cancel = app_button("fe-path-cancel", "Cancel", move |window, cx| close_modal_view(window, cx, &view));
        let this = cx.entity();
        let ok = app_button("fe-path-ok", "OK", move |window, cx| this.update(cx, |d, cx| d.submit(window, cx))).primary();
        let header = AppDialogSpec { title: display_title(self.title).into(), icon: self.icon, danger: false, width: DIALOG_WIDTH };
        dialog_layer(dialog_shell(header, form(rows), vec![cancel.into_any_element(), ok.into_any_element()], None, cx))
    }
}

// ---- credentials ----

/// A username and a password for a node. Nothing is saved: the caller
/// gets them.
pub struct CredentialsDialog {
    title: SharedString,
    action: &'static str,
    username: Entity<InputState>,
    password: Entity<InputState>,
    obscured: bool,
    on_ok: OnCredentials,
    _changes: Vec<Subscription>,
}

impl CredentialsDialog {
    pub fn open(
        window: &mut Window,
        cx: &mut App,
        title: String,
        action: &'static str,
        username: String,
        password: String,
        on_ok: impl Fn(String, String, &mut Window, &mut App) + 'static,
    ) {
        let username = cx.new(|cx| InputState::new(window, cx).default_value(username).placeholder("Username"));
        // As Dart: the field starts with the password in use, hidden.
        let password = cx.new(|cx| InputState::new(window, cx).default_value(password).placeholder("Password").masked(true));
        let focus = password.read(cx).focus_handle(cx);
        let view = cx.new(|cx| {
            let enter = |this: &mut CredentialsDialog, _: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<CredentialsDialog>| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit(window, cx);
                }
            };
            let changes = vec![cx.subscribe_in(&username, window, enter), cx.subscribe_in(&password, window, enter)];
            CredentialsDialog { title: title.into(), action, username, password, obscured: true, on_ok: Rc::new(on_ok), _changes: changes }
        });
        open_modal(window, cx, view, focus);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = self.username.read(cx).value().trim().to_string();
        let password = self.password.read(cx).value().to_string();
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
        (self.on_ok)(username, password, window, cx);
    }

    fn toggle_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.obscured = !self.obscured;
        let masked = self.obscured;
        self.password.update(cx, |s, cx| s.set_masked(masked, window, cx));
        cx.notify();
    }

    /// The user and the password in the fields.
    #[cfg(test)]
    pub(crate) fn typed(&self, cx: &App) -> (String, String) {
        (self.username.read(cx).value().to_string(), self.password.read(cx).value().to_string())
    }
}

impl Render for CredentialsDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let this = cx.entity().downgrade();
        let toggle = eye(self.obscured, p, move |window, cx| {
            let _ = this.update(cx, |d, cx| d.toggle_password(window, cx));
        });
        let rows = vec![
            text_field(&self.username).dialog_style().padding(12.0, 10.0).text_size(13.0).into_any_element(),
            gap(12.0),
            text_field(&self.password).dialog_style().padding(12.0, 10.0).text_size(13.0).suffix(toggle).into_any_element(),
        ];
        let view: AnyView = cx.entity().into();
        let cancel = app_button("fe-cred-cancel", "Cancel", move |window, cx| close_modal_view(window, cx, &view));
        let this = cx.entity();
        let ok = app_button("fe-cred-ok", self.action, move |window, cx| this.update(cx, |d, cx| d.submit(window, cx))).primary();
        let header = AppDialogSpec { title: display_title(&self.title).into(), icon: IconName::Key, danger: false, width: FORM_WIDTH };
        dialog_layer(dialog_shell(header, form(rows), vec![cancel.into_any_element(), ok.into_any_element()], None, cx))
    }
}

// ---- a custom SSH node ----

/// The port typed, or 22 for anything that is not one.
pub fn typed_port(text: &str) -> u16 {
    text.trim().parse::<u16>().ok().filter(|port| *port > 0).unwrap_or(22)
}

/// `CONNECT CUSTOM SSH`: a host that is no saved session.
pub struct CustomSshDialog {
    host: Entity<InputState>,
    port: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    obscured: bool,
    error: Option<&'static str>,
    on_ok: OnCustomSsh,
    _changes: Vec<Subscription>,
}

impl CustomSshDialog {
    pub fn open(window: &mut Window, cx: &mut App, on_ok: impl Fn(String, u16, String, String, &mut Window, &mut App) + 'static) {
        let host = cx.new(|cx| InputState::new(window, cx).placeholder("Host/IP"));
        let port = cx.new(|cx| InputState::new(window, cx).default_value("22").placeholder("Port"));
        let username = cx.new(|cx| InputState::new(window, cx).default_value("root").placeholder("Username"));
        let password = cx.new(|cx| InputState::new(window, cx).placeholder("Password").masked(true));
        let focus = host.read(cx).focus_handle(cx);
        let view = cx.new(|cx| {
            let on_event = |this: &mut CustomSshDialog, _: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<CustomSshDialog>| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change if this.error.take().is_some() => cx.notify(),
                _ => {}
            };
            let changes = [&host, &port, &username, &password].map(|input| cx.subscribe_in(input, window, on_event)).into();
            CustomSshDialog { host, port, username, password, obscured: true, error: None, on_ok: Rc::new(on_ok), _changes: changes }
        });
        open_modal(window, cx, view, focus);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.read(cx).value().trim().to_string();
        if host.is_empty() {
            self.error = Some("Enter a host or IP address.");
            cx.notify();
            return;
        }
        let port = typed_port(&self.port.read(cx).value());
        let username = self.username.read(cx).value().trim().to_string();
        let password = self.password.read(cx).value().to_string();
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
        (self.on_ok)(host, port, username, password, window, cx);
    }

    fn toggle_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.obscured = !self.obscured;
        let masked = self.obscured;
        self.password.update(cx, |s, cx| s.set_masked(masked, window, cx));
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn submit_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<&'static str> {
        self.submit(window, cx);
        self.error
    }

    #[cfg(test)]
    pub(crate) fn type_host(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.host.update(cx, |s, cx| s.set_value(text, window, cx));
    }
}

impl Render for CustomSshDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let field = |state: &Entity<InputState>| text_field(state).dialog_style().padding(12.0, 10.0).text_size(13.0);
        let this = cx.entity().downgrade();
        let toggle = eye(self.obscured, p, move |window, cx| {
            let _ = this.update(cx, |d, cx| d.toggle_password(window, cx));
        });
        let mut rows = vec![
            div()
                .flex()
                .flex_row()
                .child(div().flex_1().min_w_0().child(field(&self.host).error(self.error.is_some())))
                .child(div().ml(px(10.0)).w(px(90.0)).flex_shrink_0().child(field(&self.port)))
                .into_any_element(),
        ];
        if let Some(error) = self.error {
            rows.push(error_line(error, p));
        }
        rows.extend([
            gap(12.0),
            field(&self.username).into_any_element(),
            gap(12.0),
            field(&self.password).suffix(toggle).into_any_element(),
        ]);
        let view: AnyView = cx.entity().into();
        let cancel = app_button("fe-custom-cancel", "Cancel", move |window, cx| close_modal_view(window, cx, &view));
        let this = cx.entity();
        let ok = app_button("fe-custom-ok", "Connect", move |window, cx| this.update(cx, |d, cx| d.submit(window, cx))).primary();
        let header = AppDialogSpec { title: display_title("CONNECT CUSTOM SSH").into(), icon: IconName::AddLink, danger: false, width: FORM_WIDTH };
        dialog_layer(dialog_shell(header, form(rows), vec![cancel.into_any_element(), ok.into_any_element()], None, cx))
    }
}

// ---- appearance ----

/// `Compact`, with its sizes below: `22px · font 11.5 · icon 14px`.
pub fn density_label(density: Density) -> (&'static str, String) {
    let name = match density {
        Density::Compact => "Compact",
        Density::Standard => "Standard",
        Density::Large => "Large",
    };
    // Dart prints a double: 13.0, 15.0, 11.5.
    let font = density.font_size();
    let font = if font.fract() == 0.0 { format!("{font:.1}") } else { format!("{font}") };
    (name, format!("{}px · font {font} · icon {}px", density.row_height() as i64, density.icon_size() as i64))
}

/// `FileExplorerSettingsDialog`: every choice is saved as it is made.
pub struct AppearanceDialog {
    page: Entity<ExplorerPage>,
    focus: FocusHandle,
    _page_changes: Subscription,
}

impl AppearanceDialog {
    pub fn open(window: &mut Window, cx: &mut App, page: Entity<ExplorerPage>) {
        let focus = cx.focus_handle();
        let view = cx.new(|cx| AppearanceDialog {
            _page_changes: cx.observe(&page, |_, _, cx| cx.notify()),
            page,
            focus: focus.clone(),
        });
        open_modal(window, cx, view, focus);
    }

    fn set(&self, change: impl FnOnce(&mut Prefs), cx: &mut Context<Self>) {
        self.page.update(cx, |page, cx| {
            let mut prefs = page.prefs();
            change(&mut prefs);
            page.set_prefs(prefs, cx);
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn tile(
        &self,
        id: &'static str,
        label: &'static str,
        note: String,
        on: bool,
        p: &'static AppPalette,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Prefs) + 'static,
    ) -> AnyElement {
        let selected = p.primary.with_alpha(if p.is_light { 0.10 } else { 0.16 });
        let tile = div()
            .id(id)
            .debug_selector(move || id.to_string())
            .flex_1()
            .min_w_0()
            .mx(px(3.0))
            .px(px(10.0))
            .py(px(9.0))
            .flex()
            .flex_col()
            .rounded(px(6.0))
            .border_1()
            .border_color(if on { p.primary } else { p.input_outline() }.hsla())
            .bg(if on { selected } else { p.surface_secondary() }.hsla())
            .when(!on, |d| d.hover(|s| s.bg(p.border_subtle().hsla())))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set(&change, cx)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(
                        svg()
                            .path(if on { IconName::RadioButtonChecked } else { IconName::RadioButtonUnchecked }.path())
                            .size(px(14.0))
                            .flex_shrink_0()
                            .text_color(if on { p.primary } else { p.text }.hsla()),
                    )
                    .child(
                        div()
                            .ml(px(6.0))
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .text_color(p.primary_text().hsla())
                            .child(label),
                    ),
            )
            .child(div().mt(px(3.0)).text_size(px(10.5)).text_color(if on { p.primary } else { p.muted() }.hsla()).child(note));
        key_stop(id, tile).into_any_element()
    }

    /// Two rows as the page draws them: one under the cursor, one marked.
    fn preview(&self, prefs: Prefs, p: &'static AppPalette) -> AnyElement {
        let density = prefs.density;
        let look = Look::of(p);
        let row = |marked: bool, glyph: IconName, tint: Rgba8, name: &'static str, size: &'static str| {
            let paint = look.row(p, !marked, marked, !marked);
            let column = |s: &'static str| text_in(prefs.font, density.font_size() - 1.0).flex_shrink_0().text_color(paint.columns.hsla()).child(s);
            div()
                .h(px(density.row_height()))
                .px(px(4.0))
                .relative()
                .flex()
                .flex_row()
                .items_center()
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(1.0))
                        .bottom(px(1.0))
                        .rounded(px(row_radius(density)))
                        .border_1()
                        .border_color(paint.ring.map_or(gpui::transparent_black(), |c| c.hsla()))
                        .when_some(paint.fill, |d, fill| d.bg(fill.hsla())),
                )
                .child(div().w(px(22.0)).flex_shrink_0().when(marked, |d| {
                    d.child(svg().path(IconName::Check.path()).size(px(tick_size(density))).ml(px(3.0)).text_color(look.accent.hsla()))
                }))
                .child(svg().path(glyph.path()).size(px(density.icon_size())).flex_shrink_0().mr(px(6.0)).text_color(tint.hsla()))
                .child(text_in(prefs.font, density.font_size()).flex_1().min_w_0().truncate().text_color(paint.name.hsla()).child(name))
                .child(column("Oct 21 00:04"))
                .child(
                    text_in(prefs.font, density.font_size())
                        .w(px(columns(density, 0.0).size))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .text_color(paint.columns_hovered.hsla())
                        .child(size),
                )
        };
        let (glyph, tint) =
            if prefs.icons == IconTheme::Smart { (IconName::Tune, p.warning) } else { (IconName::InsertDriveFileOutlined, p.text) };
        div()
            .debug_selector(|| "fe-appearance-preview".to_string())
            .px(px(8.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .rounded(px(SHEET_RADIUS))
            .border_1()
            .border_color(look.edge.hsla())
            .bg(look.sheet.hsla())
            .child(row(false, IconName::FolderRounded, p.warning, "my_project_folder", "38 MB"))
            .child(row(true, glyph, tint, "server_config.yaml", "4.2 KB"))
            .into_any_element()
    }
}

fn section(title: &'static str, glyph: IconName, p: &AppPalette) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .child(svg().path(glyph.path()).size(px(14.0)).flex_shrink_0().text_color(p.muted().hsla()))
        .child(div().ml(px(6.0)).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(p.muted().hsla()).child(title))
        .into_any_element()
}

fn tiles(children: Vec<AnyElement>) -> AnyElement {
    div().flex().flex_row().children(children).into_any_element()
}

impl Render for AppearanceDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let prefs = self.page.read(cx).prefs();
        let density = [Density::Compact, Density::Standard, Density::Large]
            .into_iter()
            .map(|d| {
                let (label, note) = density_label(d);
                let id = match d {
                    Density::Compact => "fe-density-compact",
                    Density::Standard => "fe-density-standard",
                    Density::Large => "fe-density-large",
                };
                self.tile(id, label, note, prefs.density == d, p, cx, move |prefs| prefs.density = d)
            })
            .collect();
        let font = vec![
            self.tile(
                "fe-font-monospace",
                "Monospace (Terminal)",
                "Fixed-width terminal style".into(),
                prefs.font == ExplorerFont::Monospace,
                p,
                cx,
                |prefs| prefs.font = ExplorerFont::Monospace,
            ),
            self.tile(
                "fe-font-sans",
                "Sans-Serif (Modern)",
                "Modern clean system font".into(),
                prefs.font == ExplorerFont::SansSerif,
                p,
                cx,
                |prefs| prefs.font = ExplorerFont::SansSerif,
            ),
        ];
        let icons = vec![
            self.tile(
                "fe-icons-smart",
                "Smart Extension Icons",
                "Color-coded by extension".into(),
                prefs.icons == IconTheme::Smart,
                p,
                cx,
                |prefs| prefs.icons = IconTheme::Smart,
            ),
            self.tile(
                "fe-icons-classic",
                "Classic Folder & File",
                "Uniform folder & file icons".into(),
                prefs.icons == IconTheme::Classic,
                p,
                cx,
                |prefs| prefs.icons = IconTheme::Classic,
            ),
        ];
        let status = vec![
            self.tile(
                "fe-status-detailed",
                "Detailed",
                "Pane summary and F1 help hint".into(),
                prefs.status == StatusBarStyle::Detailed,
                p,
                cx,
                |prefs| prefs.status = StatusBarStyle::Detailed,
            ),
            self.tile(
                "fe-status-minimal",
                "Minimal",
                "Status dot and \"Ready\" only".into(),
                prefs.status == StatusBarStyle::Minimal,
                p,
                cx,
                |prefs| prefs.status = StatusBarStyle::Minimal,
            ),
        ];
        let archive = vec![
            self.tile(
                "fe-archive-targz",
                "tar.gz",
                "Built into every Linux server".into(),
                prefs.archive == ArchiveFormat::TarGz,
                p,
                cx,
                |prefs| prefs.archive = ArchiveFormat::TarGz,
            ),
            self.tile(
                "fe-archive-zip",
                "zip",
                "Opens on any Windows; needs zip on servers".into(),
                prefs.archive == ArchiveFormat::Zip,
                p,
                cx,
                |prefs| prefs.archive = ArchiveFormat::Zip,
            ),
        ];
        let body = div().pt(px(14.0)).px(px(20.0)).pb(px(16.0)).flex().flex_col().children(vec![
            section("DENSITY & SIZE", IconName::FormatSizeRounded, p),
            gap(8.0),
            tiles(density),
            gap(16.0),
            section("FONT FAMILY", IconName::FontDownloadOutlined, p),
            gap(8.0),
            tiles(font),
            gap(16.0),
            section("ICON THEME", IconName::PaletteOutlined, p),
            gap(8.0),
            tiles(icons),
            gap(16.0),
            section("STATUS BAR", IconName::InfoOutline, p),
            gap(8.0),
            tiles(status),
            gap(16.0),
            section("COMPRESS FORMAT", IconName::ArchiveOutlined, p),
            gap(8.0),
            tiles(archive),
            gap(16.0),
            section("LIVE PREVIEW", IconName::RemoveRedEyeOutlined, p),
            gap(8.0),
            self.preview(prefs, p),
        ]);
        let view: AnyView = cx.entity().into();
        let close_view = view.clone();
        let close = app_button("fe-appearance-close", "Close", move |window, cx| close_modal_view(window, cx, &close_view)).primary();
        let leading = div()
            .text_size(px(11.0))
            .text_color(p.muted().hsla())
            .child("Ctrl +/- to zoom  ·  Changes are saved automatically")
            .into_any_element();
        let header = AppDialogSpec {
            title: display_title("EXPLORER APPEARANCE & FONT SETTINGS").into(),
            icon: IconName::Tune,
            danger: false,
            width: 600.0,
        };
        dialog_layer(
            dialog_shell(header, body, vec![close.into_any_element()], Some(leading), cx)
                .track_focus(&self.focus)
                .on_key_down(cx.listener(move |this, e: &KeyDownEvent, window, cx| {
                    let m = e.keystroke.modifiers;
                    let key = e.keystroke.key.as_str();
                    if key == "q" && !m.modified() {
                        cx.stop_propagation();
                        close_modal_view(window, cx, &view);
                    } else if m.control && !m.alt && matches!(key, "=" | "+" | "-") {
                        // The footer says so: the density, one step.
                        cx.stop_propagation();
                        this.page.update(cx, |page, cx| page.zoom(key != "-", cx));
                        cx.notify();
                    }
                })),
        )
    }
}

// ---- help ----

/// The shortcuts that work, with Dart's words, in its two columns. Cut and
/// Properties are not in Dart.
pub const HELP_LEFT: [(&str, &str); 14] = [
    ("Tab", "Switch Pane"),
    ("Ctrl+h/l", "Focus Left/Right"),
    ("Ctrl+t", "New Tab"),
    ("Ctrl+w", "Close Tab"),
    ("Ctrl+Tab", "Next Tab"),
    ("j/k", "Move Down/Up"),
    ("Space", "Select/Unselect"),
    ("c", "Copy Selected"),
    ("Ctrl+c", "Copy to Clipboard"),
    ("Ctrl+x", "Cut to Clipboard"),
    ("d/Del", "Delete Selected"),
    ("r", "Rename Active"),
    ("Ctrl+j", "Merge Selected"),
    ("=", "Compare Selected"),
];
pub const HELP_RIGHT: [(&str, &str); 13] = [
    ("Ctrl+d", "Dual Pane"),
    ("Ctrl+Shift+S", "Appearance/Font"),
    ("Ctrl +/-", "Zoom In / Out"),
    ("/", "Filter List"),
    ("Ctrl+Space", "Browse Dest/Target"),
    ("m", "Move Selected"),
    ("Ctrl+v", "Paste from Clipboard"),
    ("n/N", "New File/Dir"),
    ("Alt+Enter", "Properties"),
    ("o/v", "Edit File"),
    ("z", "Compress Selected"),
    ("x", "Extract Archive"),
    ("q", "Exit Explorer (Esc only clears selection)"),
];

/// `FileExplorerHelpDialog`.
pub struct HelpDialog {
    focus: FocusHandle,
}

impl HelpDialog {
    pub fn open(window: &mut Window, cx: &mut App) {
        let focus = cx.focus_handle();
        let view = cx.new(|_| HelpDialog { focus: focus.clone() });
        open_modal(window, cx, view, focus);
    }
}

impl Render for HelpDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let row = |(key, what): (&'static str, &'static str)| {
            div()
                .py(px(4.0))
                .flex()
                .flex_row()
                .items_center()
                .child(
                    div().w(px(110.0)).flex_shrink_0().flex().child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(p.input_outline().hsla())
                            .bg(p.surface_secondary().hsla())
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text.hsla())
                            .child(key),
                    ),
                )
                .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(p.primary_text().hsla()).child(what))
        };
        let body = div()
            .pt(px(14.0))
            .px(px(20.0))
            .pb(px(14.0))
            .flex()
            .flex_row()
            .items_start()
            .child(div().flex_1().min_w_0().flex().flex_col().children(HELP_LEFT.map(row)))
            .child(div().w(px(20.0)).flex_shrink_0())
            .child(div().flex_1().min_w_0().flex().flex_col().children(HELP_RIGHT.map(row)));
        let leading =
            div().text_size(px(11.0)).text_color(p.muted().hsla()).child("Press Enter or Esc to close").into_any_element();
        let header = AppDialogSpec { title: "Keyboard Shortcuts".into(), icon: IconName::KeyboardOutlined, danger: false, width: 620.0 };
        let view: AnyView = cx.entity().into();
        dialog_layer(
            dialog_shell(header, body, Vec::new(), Some(leading), cx).track_focus(&self.focus).on_key_down(cx.listener(
                move |_, e: &KeyDownEvent, window, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space" | "q") && !e.keystroke.modifiers.modified() {
                        cx.stop_propagation();
                        close_modal_view(window, cx, &view);
                    }
                },
            )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_in_capitals_are_shown_in_title_case() {
        assert_eq!(display_title("EXPLORER APPEARANCE & FONT SETTINGS"), "Explorer Appearance & Font Settings");
        assert_eq!(display_title("CONNECT CUSTOM SSH"), "Connect Custom SSH");
        assert_eq!(display_title("MOVE TO OTHER PANE"), "Move to Other Pane");
        assert_eq!(display_title("TO THE END"), "To the End");
        assert_eq!(display_title("Credentials for SSH (10.0.0.1)"), "Credentials for SSH (10.0.0.1)");
        assert_eq!(display_title("Credentials for F5-PROD"), "Credentials for F5-Prod");
        assert_eq!(display_title("A B"), "A B");
    }

    #[test]
    fn a_port_that_is_none_is_22() {
        assert_eq!(typed_port("2222"), 2222);
        assert_eq!(typed_port(" 22 "), 22);
        assert_eq!(typed_port(""), 22);
        assert_eq!(typed_port("ssh"), 22);
        assert_eq!(typed_port("0"), 22);
        assert_eq!(typed_port("70000"), 22);
    }

    #[test]
    fn a_density_names_its_sizes_as_dart_prints_them() {
        assert_eq!(density_label(Density::Compact), ("Compact", "22px · font 11.5 · icon 14px".to_string()));
        assert_eq!(density_label(Density::Standard), ("Standard", "28px · font 13.0 · icon 18px".to_string()));
        assert_eq!(density_label(Density::Large), ("Large", "34px · font 15.0 · icon 22px".to_string()));
    }

    #[test]
    fn the_help_lists_only_what_works() {
        let keys: Vec<&str> = HELP_LEFT.iter().chain(HELP_RIGHT.iter()).map(|(key, _)| *key).collect();
        assert!(keys.contains(&"Ctrl+t"));
        // Dart's rows, with Compress Selected and Extract Archive after Edit File,
        // Cut after Copy to Clipboard, and Properties.
        assert_eq!(keys.len(), 27);
        let left = |key| HELP_LEFT.iter().position(|(k, _)| *k == key).unwrap();
        assert_eq!(left("Ctrl+x"), left("Ctrl+c") + 1);
        assert!(keys.contains(&"Alt+Enter"));
        let at = |key| HELP_RIGHT.iter().position(|(k, _)| *k == key).unwrap();
        assert_eq!((HELP_RIGHT[at("z")].1, HELP_RIGHT[at("x")].1), ("Compress Selected", "Extract Archive"));
        assert_eq!((at("o/v") + 1, at("z") + 1, at("x") + 1), (at("z"), at("x"), at("q")));
    }
}
