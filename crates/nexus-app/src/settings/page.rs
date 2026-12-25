//! The Settings page (`settings_screen.dart`, commit eec7d17). A change is
//! written at once, and a control shows what the file holds: a write that
//! was refused is told in a toast and the control goes back.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, PathPromptOptions, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, TextRun,
    WeakEntity, Window, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{InputEvent, InputState};
use nexus_core::settings::{
    AppTheme, STATUS_BAR_FONT_SIZE_MAX, STATUS_BAR_FONT_SIZE_MIN, Settings, SettingsStore, TAB_WIDTH_CHOICES, TabStyle,
    TerminalFontFamily, TerminalThemeMode, clean_interface_font,
};
use nexus_core::connection::local::{ShellNote, default_local_shell, local_shell_note};
use nexus_core::workspace::Workspace;

#[path = "notebook.rs"]
mod notebook;

use crate::assets::IconName;
use crate::palette::items::theme_name;
use crate::settings::controls::{
    FolderRow, StepRow, Taps, TileFont, TileLines, accent_outlined_button, outlined_small_button, can_step_down, can_step_up, control_row, filled_button, folder_row, font_size_choices, font_size_label, note, outlined_button, percent, row_label,
    reset_button, section_title, space, square_button, step_row, stepped, tab_style_note, tab_width_label, text_button, tile_lines,
};
use crate::shell::shortcuts_dialog::ShortcutsDialog;
use crate::shell::toast::ToastKind;
use crate::terminal::view::terminal_font_family;
use crate::theme::Theme;
use crate::theme::palette::AppPalette;
use crate::widgets::field::{checkbox, text_field};
use crate::widgets::fuzzy_dropdown::FuzzyDropdown;
use crate::widgets::key_focus::reveal_in;

/// What of the font the page is drawn in places the lines of a tile
/// ([`tile_lines`]). The page is drawn inside the root, whose font is the
/// window's text style by now.
fn tile_font(window: &mut Window) -> TileFont {
    let font = window.text_style().font();
    let system = window.text_system().clone();
    let id = system.resolve_font(&font);
    // The descent is under the baseline: negative in the font's own numbers.
    let (ascent, descent) = (f32::from(system.ascent(id, px(1.0))), f32::from(system.descent(id, px(1.0))).abs());
    // What gpui will lay a line of that size out with.
    let drawn = |size: f32| {
        let run = TextRun { len: 1, font: font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
        let line = system.shape_line("x".into(), px(size), &[run], None);
        (f32::from(line.ascent), f32::from(line.descent))
    };
    TileFont { ratio: if ascent + descent > 0.0 { ascent / (ascent + descent) } else { 0.8 }, title: drawn(12.0), folder: drawn(11.0) }
}

/// What the page asks of the root.
pub enum SettingsEvent {
    Toast(SharedString, ToastKind, Duration),
    /// The app theme was saved: the window takes it.
    AppTheme(AppTheme),
    /// The session storage was opened again, for another sessions folder:
    /// what the root read from it at the start is to be read again.
    SessionsReopened,
}

/// The Tab Width choices (`[0, ...kTabWidthChoices]`); 0 fits each label.
fn tab_widths() -> Vec<i64> {
    std::iter::once(0).chain(TAB_WIDTH_CHOICES).collect()
}

/// The stepper rows of Theme & Font, in Dart's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stepper {
    Zoom,
    FontWeight,
    LineHeight,
    CellWidth,
    ScrollSpeed,
}

impl Stepper {
    pub(crate) const ALL: [Stepper; 5] =
        [Stepper::Zoom, Stepper::FontWeight, Stepper::LineHeight, Stepper::CellWidth, Stepper::ScrollSpeed];

    /// The `id` of Dart's `_stepperRow`.
    fn id(self) -> &'static str {
        match self {
            Stepper::Zoom => "zoom",
            Stepper::FontWeight => "font_weight",
            Stepper::LineHeight => "line_height",
            Stepper::CellWidth => "cell_width",
            Stepper::ScrollSpeed => "scroll_speed",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Stepper::Zoom => "Zoom:",
            Stepper::FontWeight => "Font Weight:",
            Stepper::LineHeight => "Line Height:",
            Stepper::CellWidth => "Cell Width:",
            Stepper::ScrollSpeed => "Scroll Speed:",
        }
    }

    /// Smallest value, largest value and the size of a step.
    fn range(self) -> (f64, f64, f64) {
        match self {
            Stepper::Zoom => (0.5, 2.0, 0.1),
            Stepper::FontWeight => (100.0, 900.0, 100.0),
            Stepper::LineHeight => (0.8, 2.0, 0.05),
            Stepper::CellWidth => (0.8, 1.5, 0.05),
            Stepper::ScrollSpeed => (0.25, 4.0, 0.25),
        }
    }

    fn value(self, s: &Settings) -> f64 {
        match self {
            Stepper::Zoom => s.ui_zoom,
            Stepper::FontWeight => s.nexus_terminal_font_weight as f64,
            Stepper::LineHeight => s.nexus_terminal_line_height,
            Stepper::CellWidth => s.nexus_terminal_cell_width,
            Stepper::ScrollSpeed => s.nexus_terminal_scroll_speed,
        }
    }

    fn set(self, s: &mut Settings, value: f64) {
        match self {
            Stepper::Zoom => s.ui_zoom = value,
            Stepper::FontWeight => s.nexus_terminal_font_weight = value.round() as i64,
            Stepper::LineHeight => s.nexus_terminal_line_height = value,
            Stepper::CellWidth => s.nexus_terminal_cell_width = value,
            Stepper::ScrollSpeed => s.nexus_terminal_scroll_speed = value,
        }
    }

    /// One step up or down from what `s` holds now.
    fn apply(self, s: &mut Settings, up: bool) {
        let (min, max, step) = self.range();
        let next = stepped(self.value(s), if up { step } else { -step }, min, max);
        self.set(s, next);
    }

    /// The value as the row shows it (`format`).
    fn text(self, s: &Settings) -> String {
        match self {
            Stepper::FontWeight => s.nexus_terminal_font_weight.to_string(),
            _ => percent(self.value(s)),
        }
    }

    /// The value `Reset` sets and the id of the button, for a row that
    /// has one (`reset:` of `_stepperRow`).
    fn reset(self) -> Option<(f64, &'static str)> {
        match self {
            Stepper::Zoom => Some((1.0, "settings_zoom_reset")),
            _ => None,
        }
    }

    fn hint(self, s: &Settings) -> Option<String> {
        match self {
            Stepper::Zoom => Some("Everything: terminals, panels, text.".to_string()),
            Stepper::FontWeight => Some(format!(
                "Bold text is {} (nexus_terminal_font_weight_bold in settings.yaml).",
                s.nexus_terminal_font_weight_bold
            )),
            _ => None,
        }
    }

    fn can_down(self, s: &Settings) -> bool {
        can_step_down(self.value(s), self.range().0)
    }

    fn can_up(self, s: &Settings) -> bool {
        can_step_up(self.value(s), self.range().1)
    }
}

/// Smallest and largest terminal font size (`setNexusTerminalFontSize`).
const FONT_SIZE_RANGE: (f64, f64) = (8.0, 36.0);

/// `(N pt)` beside the sample (`toInt`).
fn font_size_note(s: &Settings) -> String {
    format!("({} pt)", s.nexus_terminal_font_size as i64)
}

/// The size the sample is drawn at: the terminal's, within 10 and 18.
fn preview_font_size(s: &Settings) -> f32 {
    s.nexus_terminal_font_size.clamp(10.0, 18.0) as f32
}

/// `toStringAsFixed(1)` and ` pt`.
fn status_bar_font_size_text(s: &Settings) -> String {
    format!("{:.1} pt", s.status_bar_font_size)
}

/// Whether typed `text` is to be written: not when it is what the file
/// holds once the write under way has ended.
fn text_is_new(text: &str, in_flight: Option<&str>, stored: &str) -> bool {
    text != in_flight.unwrap_or(stored)
}

/// The settings that are typed: saved on Enter and when the field loses
/// the focus (`onSubmitted` and the focus listeners of the Dart screen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TextSetting {
    InterfaceFont,
    LocalShell,
}

impl TextSetting {
    const ALL: [TextSetting; 2] = [TextSetting::InterfaceFont, TextSetting::LocalShell];

    fn stored(self, s: &Settings) -> &str {
        match self {
            TextSetting::InterfaceFont => &s.interface_font,
            TextSetting::LocalShell => &s.local_shell,
        }
    }

    /// What `setInterfaceFont` and `setLocalShell` store for typed text.
    fn cleaned(self, typed: &str) -> String {
        match self {
            TextSetting::InterfaceFont => clean_interface_font(typed),
            TextSetting::LocalShell => typed.trim().to_string(),
        }
    }

    fn set(self, s: &mut Settings, value: String) {
        match self {
            TextSetting::InterfaceFont => s.interface_font = value,
            TextSetting::LocalShell => s.local_shell = value,
        }
    }

    /// `hintText`.
    fn hint(self) -> &'static str {
        match self {
            TextSetting::InterfaceFont => "Installed font name, Enter to apply",
            TextSetting::LocalShell => default_local_shell(),
        }
    }
}

/// The name the save dialog of the export offers (`suggestedName`).
const EXPORT_NAME: &str = "nexus_fx_sessions.json";

/// The folders of the Logs section, and the one of the Runbooks section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderSetting {
    Logs,
    Sessions,
    Runbooks,
}

impl FolderSetting {
    fn stored(self, s: &Settings) -> &str {
        match self {
            FolderSetting::Logs => &s.logs_folder,
            FolderSetting::Sessions => &s.sessions_folder,
            FolderSetting::Runbooks => &s.runbook_folder,
        }
    }

    fn set(self, s: &mut Settings, folder: String) {
        match self {
            FolderSetting::Logs => s.logs_folder = folder,
            FolderSetting::Sessions => s.sessions_folder = folder,
            FolderSetting::Runbooks => s.runbook_folder = folder,
        }
    }
}

/// The field of a [`TextSetting`].
struct TypedField {
    input: Entity<InputState>,
    /// The text being written, from Enter or the loss of the focus. Enter
    /// brings the loss of the focus with it, and that is one save.
    in_flight: Option<String>,
    #[cfg(test)]
    saves: usize,
    _events: Subscription,
}

/// The line under the Local shell field for `setting`.
fn shell_note_for(setting: &str) -> ShellNote {
    // Dart asks `File(..).existsSync()`: a folder is not a shell.
    local_shell_note(setting, &|name| std::env::var(name).ok(), &|path| std::path::Path::new(path).is_file())
}

/// A dropdown whose pick goes to `pick` on the page.
fn dropdown<T: Clone + PartialEq + 'static>(
    items: &[T],
    label: fn(&T) -> String,
    selected: &T,
    this: &WeakEntity<SettingsPage>,
    pick: fn(&mut SettingsPage, T, &mut Context<SettingsPage>),
    cx: &mut App,
) -> Entity<FuzzyDropdown<T>> {
    let this = this.clone();
    let at = items.iter().position(|item| item == selected);
    cx.new(|_| {
        FuzzyDropdown::new(items.to_vec(), label, at, move |item, _, cx| {
            let item = item.clone();
            let _ = this.update(cx, |page, cx| pick(page, item, cx));
        })
    })
}

/// A change of the settings, and what hears whether it was written.
type Write = (Box<dyn Fn(&mut Settings) + Send>, Box<dyn FnOnce(&mut SettingsPage, bool, &mut Context<SettingsPage>)>);

/// Makes `dropdown` show `value`.
fn select<T: Clone + PartialEq + 'static>(dropdown: &Entity<FuzzyDropdown<T>>, items: &[T], value: &T, cx: &mut App) {
    let at = items.iter().position(|item| item == value);
    dropdown.update(cx, |d, cx| d.set_selected(at, cx));
}

pub struct SettingsPage {
    workspace: Workspace,
    /// What the settings file holds, as of the last `sync_from_store`.
    stored: Settings,
    app_theme: Entity<FuzzyDropdown<AppTheme>>,
    terminal_theme: Entity<FuzzyDropdown<TerminalThemeMode>>,
    terminal_font: Entity<FuzzyDropdown<TerminalFontFamily>>,
    font_size: Entity<FuzzyDropdown<f64>>,
    tab_style: Entity<FuzzyDropdown<TabStyle>>,
    tab_width: Entity<FuzzyDropdown<i64>>,
    notebook: notebook::NotebookFields,
    interface_font: TypedField,
    local_shell: TypedField,
    /// What new local tabs will start: worked out for another shell and
    /// when the page comes up, as it asks the disk.
    shell_note: ShellNote,
    /// The press of a Material button under way.
    taps: Taps,
    #[cfg(test)]
    reopenings: usize,
    /// The writes asked for and not begun, oldest first. One runs at a
    /// time, so the file ends on the one asked for last.
    writes: VecDeque<Write>,
    writing: bool,
    /// The text fields are to take the stored text. That needs a window,
    /// which `sync_from_store` has not: it is done as the page draws.
    fields_stale: bool,
    /// Where the focus goes from a text field: a click on the page that
    /// hits no control, and Enter in the field (Flutter's fields give the
    /// focus up on both, and a field is saved when it loses the focus).
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The fonts of this PC, for the sample of the terminal font.
    installed_fonts: Vec<String>,
    /// The theme can change elsewhere (the palette, a retried import).
    _theme: Subscription,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

impl SettingsPage {
    pub fn new(workspace: Workspace, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let stored = workspace.settings().lock().unwrap_or_else(|e| e.into_inner()).get().clone();
        let app = cx.global::<Theme>().app;
        let this = cx.weak_entity();
        let theme = cx.observe_global::<Theme>(|page, cx| page.sync_from_store(cx));
        let mut typed = |setting: TextSetting, cx: &mut Context<Self>| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(setting.stored(&stored).to_string()).placeholder(setting.hint()));
            // `onSubmitted`, and the listener of the field's focus node.
            let events = cx.subscribe_in(&input, window, move |page: &mut Self, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    page.commit(setting, cx);
                    window.focus(&page.focus, cx);
                }
                InputEvent::Blur => page.commit(setting, cx),
                _ => {}
            });
            TypedField {
                input,
                in_flight: None,
                #[cfg(test)]
                saves: 0,
                _events: events,
            }
        };
        let (interface_font, local_shell) = (typed(TextSetting::InterfaceFont, cx), typed(TextSetting::LocalShell, cx));
        SettingsPage {
            app_theme: dropdown(AppTheme::ALL, |t| theme_name(*t).to_string(), &app, &this, Self::pick_app_theme, cx),
            terminal_theme: dropdown(
                TerminalThemeMode::ALL,
                |m| m.label().to_string(),
                &stored.nexus_terminal_theme_mode,
                &this,
                Self::pick_terminal_theme,
                cx,
            ),
            terminal_font: dropdown(
                TerminalFontFamily::ALL,
                |f| f.label().to_string(),
                &stored.nexus_terminal_font_family,
                &this,
                Self::pick_terminal_font,
                cx,
            ),
            font_size: dropdown(
                &font_size_choices(stored.nexus_terminal_font_size),
                font_size_label,
                &stored.nexus_terminal_font_size,
                &this,
                Self::pick_font_size,
                cx,
            ),
            tab_style: dropdown(TabStyle::ALL, |s| s.label().to_string(), &stored.nexus_tab_style, &this, Self::pick_tab_style, cx),
            tab_width: dropdown(&tab_widths(), tab_width_label, &stored.nexus_tab_width, &this, Self::pick_tab_width, cx),
            notebook: notebook::NotebookFields::new(&stored, &this, cx),
            interface_font,
            local_shell,
            shell_note: shell_note_for(&stored.local_shell),
            taps: Taps::default(),
            #[cfg(test)]
            reopenings: 0,
            writes: VecDeque::new(),
            writing: false,
            fields_stale: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            installed_fonts: window.text_system().all_font_names(),
            workspace,
            stored,
            _theme: theme,
        }
    }

    /// Writes `change` to the settings file off the UI thread.
    pub(crate) fn save(&mut self, change: impl Fn(&mut Settings) + Send + 'static, cx: &mut Context<Self>) {
        self.save_then(change, |_, _, _| {}, cx);
    }

    /// As [`Self::save`]; `after` hears whether the write succeeded. A
    /// refused write is told in a toast. Either way every control then
    /// shows what the file holds, and every window is drawn again: tabs,
    /// terminals and the status bar read the settings as they draw.
    ///
    /// The writes run one at a time, in the order they were asked for: a
    /// field saved as it loses the focus to a button is written before
    /// what the button does.
    pub(crate) fn save_then(
        &mut self,
        change: impl Fn(&mut Settings) + Send + 'static,
        after: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.writes.push_back((Box::new(change), Box::new(after)));
        if !self.writing {
            self.write_next(cx);
        }
    }

    /// Begins the oldest write asked for. The one after it begins when
    /// this one has ended.
    fn write_next(&mut self, cx: &mut Context<Self>) {
        let Some((change, after)) = self.writes.pop_front() else {
            self.writing = false;
            return;
        };
        self.writing = true;
        let store = self.workspace.settings();
        cx.spawn(async move |this, cx| {
            let written = cx.background_executor().spawn(async move { SettingsStore::update_blocking(&store, change) }).await;
            let _ = this.update(cx, |page, cx| {
                let saved = written.is_ok();
                if let Err(error) = written {
                    cx.emit(SettingsEvent::Toast(
                        format!("Settings were not saved: {error}").into(),
                        ToastKind::Error,
                        Duration::from_secs(4),
                    ));
                }
                after(page, saved, cx);
                page.sync_from_store(cx);
                cx.refresh_windows();
                page.write_next(cx);
            });
        })
        .detach();
    }

    /// The page comes up. Other parts of the app write the settings file
    /// too, and the shell may have come or gone on disk.
    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        self.sync_from_store(cx);
        self.shell_note = shell_note_for(&self.stored.local_shell);
    }

    /// A toast of 4 s, as a `SnackBar` stays.
    fn tell(&mut self, text: String, kind: ToastKind, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Toast(text.into(), kind, Duration::from_secs(4)));
    }

    /// `Export Sessions to JSON`: the save dialog, in the Documents folder
    /// with the name [`EXPORT_NAME`], then every folder and session into
    /// the file picked, as it was named. The file holds what the session
    /// files hold, passwords too.
    fn export_sessions(&mut self, cx: &mut Context<Self>) {
        let directory = self.workspace.paths().documents().to_path_buf();
        let picked = cx.prompt_for_new_path(&directory, Some(EXPORT_NAME));
        let sessions = self.workspace.sessions();
        cx.spawn(async move |this, cx| {
            let outcome = picked.await.map(|picked| picked.map(|path| path.map(|path| vec![path])));
            let Ok(Some(path)) = this.update(cx, |page, cx| page.picked(outcome, cx)) else { return };
            let to = path.clone();
            let written = cx
                .background_executor()
                .spawn(async move { sessions.lock().unwrap_or_else(|e| e.into_inner()).export_to_file(&to) })
                .await;
            let _ = this.update(cx, |page, cx| match written {
                Ok(()) => page.tell(format!("Exported to {}", path.display()), ToastKind::Success, cx),
                Err(error) => page.tell(error.to_string(), ToastKind::Error, cx),
            });
        })
        .detach();
    }

    /// `Import Sessions from JSON` (`importFromFile`, `merge: true`):
    /// folders and sessions whose id is new are added; an id the app has
    /// keeps the app's copy.
    fn import_sessions(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        let sessions = self.workspace.sessions();
        cx.spawn(async move |this, cx| {
            let outcome = picked.await;
            let Ok(Some(path)) = this.update(cx, |page, cx| page.picked(outcome, cx)) else { return };
            let from = path.clone();
            let read = cx
                .background_executor()
                .spawn(async move { sessions.lock().unwrap_or_else(|e| e.into_inner()).import_from_file(&from, true) })
                .await;
            let _ = this.update(cx, |page, cx| {
                match read {
                    Ok(()) => page.tell(format!("Imported sessions from {}", path.display()), ToastKind::Success, cx),
                    Err(error) => page.tell(error.to_string(), ToastKind::Error, cx),
                }
                cx.refresh_windows();
            });
        })
        .detach();
    }

    /// What a picker gave: the first path, or nothing for a cancelled one.
    /// A picker that could not be shown is told in a toast. (The outer
    /// error is the picker dropped before it answered.)
    fn picked<E: std::fmt::Display, Dropped>(
        &mut self,
        outcome: Result<Result<Option<Vec<PathBuf>>, E>, Dropped>,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        match outcome {
            Ok(Ok(paths)) => paths?.into_iter().next(),
            Ok(Err(error)) => {
                cx.emit(SettingsEvent::Toast(
                    format!("The picker could not be opened: {error}").into(),
                    ToastKind::Error,
                    Duration::from_secs(4),
                ));
                None
            }
            Err(_) => None,
        }
    }

    /// Makes every control show the stored value. The app theme is the one
    /// on screen: the palette shows a theme before it is written.
    pub(crate) fn sync_from_store(&mut self, cx: &mut Context<Self>) {
        let stored = self.workspace.settings().lock().unwrap_or_else(|e| e.into_inner()).get().clone();
        let another_shell = stored.local_shell != self.stored.local_shell;
        self.stored = stored;
        let s = &self.stored;
        let app = cx.global::<Theme>().app;
        select(&self.app_theme, AppTheme::ALL, &app, cx);
        select(&self.terminal_theme, TerminalThemeMode::ALL, &s.nexus_terminal_theme_mode, cx);
        select(&self.terminal_font, TerminalFontFamily::ALL, &s.nexus_terminal_font_family, cx);
        // The list holds a size typed into the file only while it is in use.
        let sizes = font_size_choices(s.nexus_terminal_font_size);
        let at = sizes.iter().position(|size| *size == s.nexus_terminal_font_size);
        self.font_size.update(cx, |d, cx| d.set_items(sizes, at, cx));
        select(&self.tab_style, TabStyle::ALL, &s.nexus_tab_style, cx);
        select(&self.tab_width, &tab_widths(), &s.nexus_tab_width, cx);
        self.notebook.sync(s, cx);
        if another_shell {
            self.shell_note = shell_note_for(&s.local_shell);
        }
        self.fields_stale = true;
        cx.notify();
    }

    /// `_onSettingsChanged`: a text field that is not being typed in shows
    /// the stored text.
    fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for setting in TextSetting::ALL {
            let stored = setting.stored(&self.stored).to_string();
            // A text on its way to the file is the newer one: this may be
            // the end of a write that was ahead of it.
            if self.typed(setting).in_flight.is_some() {
                continue;
            }
            self.typed(setting).input.clone().update(cx, |field, cx| {
                if !field.focus_handle(cx).is_focused(window) && field.value() != stored {
                    field.set_value(stored, window, cx);
                }
            });
        }
    }

    fn typed(&self, setting: TextSetting) -> &TypedField {
        match setting {
            TextSetting::InterfaceFont => &self.interface_font,
            TextSetting::LocalShell => &self.local_shell,
        }
    }

    fn typed_mut(&mut self, setting: TextSetting) -> &mut TypedField {
        match setting {
            TextSetting::InterfaceFont => &mut self.interface_font,
            TextSetting::LocalShell => &mut self.local_shell,
        }
    }

    /// `_commitInterfaceFont` and `_commitLocalShell`: the text of the
    /// field as its setter stores it. Nothing is written when it is the
    /// stored text already.
    fn commit(&mut self, setting: TextSetting, cx: &mut Context<Self>) {
        let text = setting.cleaned(self.typed(setting).input.read(cx).value().as_ref());
        let in_flight = self.typed(setting).in_flight.clone();
        if !text_is_new(&text, in_flight.as_deref(), setting.stored(&self.stored)) {
            if in_flight.is_none() {
                // The field may hold another shape of it.
                self.fields_stale = true;
                cx.notify();
            }
            return;
        }
        let field = self.typed_mut(setting);
        field.in_flight = Some(text.clone());
        #[cfg(test)]
        {
            field.saves += 1;
        }
        let written = text.clone();
        self.save_then(
            move |s| setting.set(s, text.clone()),
            move |page, _, _| {
                // A later text may be under way by now.
                let field = page.typed_mut(setting);
                if field.in_flight.as_deref() == Some(written.as_str()) {
                    field.in_flight = None;
                }
            },
            cx,
        );
    }

    /// The page or one of its text fields has the focus.
    pub(crate) fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
            || TextSetting::ALL.iter().any(|setting| self.typed(*setting).input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// `Browse…`: the shell is the program picked (`openFile`).
    fn browse_shell(&mut self, cx: &mut Context<Self>) {
        let picked =
            cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Use This Shell".into()) });
        cx.spawn(async move |this, cx| {
            let outcome = picked.await;
            let _ = this.update(cx, |page, cx| {
                let Some(path) = page.picked(outcome, cx) else { return };
                let shell = path.display().to_string().trim().to_string();
                page.save(move |s| s.local_shell = shell.clone(), cx);
            });
        })
        .detach();
    }

    /// `Use Default`.
    fn reset_shell(&mut self, cx: &mut Context<Self>) {
        self.save(|s| s.local_shell.clear(), cx);
    }

    /// The folder `setting` puts to use, and whether it is the app's own
    /// (`effectiveLogsFolder`, `effectiveSessionsFolder`), by the rules
    /// the workspace goes by: a blank setting is the default.
    fn folder_in_use(&self, setting: FolderSetting) -> (String, bool) {
        let picked = setting.stored(&self.stored).trim();
        if !picked.is_empty() {
            return (picked.to_string(), false);
        }
        let paths = self.workspace.paths();
        let default = match setting {
            FolderSetting::Logs => paths.default_logs_dir(),
            FolderSetting::Sessions => paths.default_sessions_dir(),
            FolderSetting::Runbooks => paths.default_runbook_dir(),
        };
        (default.display().to_string(), true)
    }

    /// `Choose Folder…`: the folder picker, under the button
    /// `Use This Folder`.
    fn choose_folder(&mut self, setting: FolderSetting, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use This Folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let outcome = picked.await;
            let _ = this.update(cx, |page, cx| {
                let Some(folder) = page.picked(outcome, cx) else { return };
                page.set_folder(setting, folder.display().to_string(), cx);
            });
        })
        .detach();
    }

    /// `setLogsFolder` and `setSessionsFolder`; `""` is the default
    /// folder. Session logs begun from now on go to the new logs folder:
    /// the workspace reads the setting as a session opens.
    fn set_folder(&mut self, setting: FolderSetting, folder: String, cx: &mut Context<Self>) {
        let folder = folder.trim().to_string();
        self.save_then(
            move |s| setting.set(s, folder.clone()),
            move |page, saved, cx| {
                // Dart opens the storage again after `setSessionsFolder`,
                // also for the folder in use. Not after a refused write:
                // the sessions would be of a folder the file does not name.
                if saved && setting == FolderSetting::Sessions {
                    page.reopen_sessions(cx);
                }
            },
            cx,
        );
    }

    /// `openStorage` for the folder the settings now name. Nothing is
    /// moved or deleted, and open tabs stay connected.
    fn reopen_sessions(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        {
            self.reopenings += 1;
        }
        let workspace = self.workspace.clone();
        cx.spawn(async move |this, cx| {
            // Reads the folder.
            cx.background_executor().spawn(async move { workspace.reopen_sessions() }).await;
            let _ = this.update(cx, |_, cx| {
                cx.emit(SettingsEvent::SessionsReopened);
                cx.refresh_windows();
            });
        })
        .detach();
    }

    /// `setAppTheme`. The root owns the theme of the window; it takes the
    /// new one once it is written.
    pub(crate) fn pick_app_theme(&mut self, theme: AppTheme, cx: &mut Context<Self>) {
        self.save_then(
            move |s| s.app_theme = theme,
            move |_, saved, cx| {
                if saved {
                    cx.emit(SettingsEvent::AppTheme(theme));
                }
            },
            cx,
        );
    }

    /// `setNexusTerminalThemeMode`: the terminals watch the theme and
    /// recolour.
    pub(crate) fn pick_terminal_theme(&mut self, mode: TerminalThemeMode, cx: &mut Context<Self>) {
        self.save_then(
            move |s| s.nexus_terminal_theme_mode = mode,
            move |_, saved, cx| {
                if saved {
                    let app = cx.global::<Theme>().app;
                    cx.set_global(Theme { app, terminal_mode: mode });
                }
            },
            cx,
        );
    }

    pub(crate) fn pick_terminal_font(&mut self, font: TerminalFontFamily, cx: &mut Context<Self>) {
        self.save(move |s| s.nexus_terminal_font_family = font, cx);
    }

    /// `setNexusTerminalFontSize`.
    pub(crate) fn pick_font_size(&mut self, size: f64, cx: &mut Context<Self>) {
        self.save(move |s| s.nexus_terminal_font_size = size.clamp(FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1), cx);
    }

    /// The "−" and "+" beside the font size: one point. The step is taken
    /// from the size in the file when the write happens, so that clicks
    /// faster than the writes each count.
    pub(crate) fn step_font_size(&mut self, up: bool, cx: &mut Context<Self>) {
        let delta = if up { 1.0 } else { -1.0 };
        self.save(
            move |s| s.nexus_terminal_font_size = (s.nexus_terminal_font_size + delta).clamp(FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1),
            cx,
        );
    }

    /// "−" or "+" of a stepper row; see [`Self::step_font_size`].
    pub(crate) fn step(&mut self, stepper: Stepper, up: bool, cx: &mut Context<Self>) {
        self.save(move |s| stepper.apply(s, up), cx);
    }

    /// `onChanged(reset)`.
    pub(crate) fn reset_stepper(&mut self, stepper: Stepper, cx: &mut Context<Self>) {
        if let Some((value, _)) = stepper.reset() {
            self.save(move |s| stepper.set(s, value), cx);
        }
    }

    /// `setStatusBarFontSize`: half a point.
    pub(crate) fn step_status_bar_font_size(&mut self, up: bool, cx: &mut Context<Self>) {
        let delta = if up { 0.5 } else { -0.5 };
        self.save(
            move |s| s.status_bar_font_size = (s.status_bar_font_size + delta).clamp(STATUS_BAR_FONT_SIZE_MIN, STATUS_BAR_FONT_SIZE_MAX),
            cx,
        );
    }

    pub(crate) fn pick_tab_style(&mut self, style: TabStyle, cx: &mut Context<Self>) {
        self.save(move |s| s.nexus_tab_style = style, cx);
    }

    pub(crate) fn pick_tab_width(&mut self, width: i64, cx: &mut Context<Self>) {
        self.save(move |s| s.nexus_tab_width = width, cx);
    }

    /// The other value than the file holds when the write happens, so that
    /// two clicks faster than a write are two toggles.
    pub(crate) fn toggle_show_sessions_at_startup(&mut self, cx: &mut Context<Self>) {
        // What the box does not show, as `onChanged` gets the value
        // clicked: the Sessions dialog may have written the file since.
        // The box shows it at once, so a second click before the write
        // has ended sets the other value again.
        let show = !self.stored.show_session_dialog_at_startup;
        self.stored.show_session_dialog_at_startup = show;
        self.save(move |s| s.show_session_dialog_at_startup = show, cx);
    }

    /// "Show send progress" of the Runbooks section.
    pub(crate) fn toggle_send_progress(&mut self, cx: &mut Context<Self>) {
        let on = !self.stored.nexus_runbook_show_send_progress;
        self.stored.nexus_runbook_show_send_progress = on;
        self.save(move |s| s.nexus_runbook_show_send_progress = on, cx);
    }


    /// `setTransferNotifications`: the other value than the file holds when
    /// the write happens, as for the startup box.
    pub(crate) fn toggle_transfer_notifications(&mut self, cx: &mut Context<Self>) {
        let on = !self.stored.transfer_notifications;
        self.stored.transfer_notifications = on;
        self.save(move |s| s.transfer_notifications = on, cx);
    }

    pub(crate) fn toggle_agent_sounds(&mut self, cx: &mut Context<Self>) {
        let on = !self.stored.agent_sounds;
        self.stored.agent_sounds = on;
        self.save(move |s| s.agent_sounds = on, cx);
    }

    /// The Terminal Font Size row: the list, "−", "+", and a sample of the
    /// terminal font at that size.
    fn render_font_size_row(&self, p: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.stored;
        let size = s.nexus_terminal_font_size;
        let family = terminal_font_family(s.nexus_terminal_font_family, &self.installed_fonts);
        let (dec, inc) = (cx.weak_entity(), cx.weak_entity());
        let sample = div()
            .debug_selector(|| "settings_font_size_sample".to_string())
            .px(px(12.0))
            .py(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .rounded(px(6.0))
            .bg(p.surface.hsla())
            .border_1()
            .border_color(p.input_border.hsla())
            .child(svg().path(IconName::Terminal.path()).size(px(15.0)).flex_shrink_0().text_color(p.primary.hsla()))
            .child(
                div()
                    .ml(px(8.0))
                    .font_family(family)
                    .text_size(px(preview_font_size(s)))
                    .text_color(p.primary_text().hsla())
                    .child("nexus@terminal:~ $"),
            )
            .child(div().ml(px(8.0)).text_size(px(11.0)).text_color(p.muted().hsla()).child(font_size_note(s)));
        control_row("Terminal Font Size:", "settings_font_size", self.font_size.clone(), p)
            .child(div().w(px(8.0)).flex_shrink_0())
            .child(square_button(
                "settings_font_size_dec",
                IconName::Remove,
                "Decrease font size (1 pt)",
                size > FONT_SIZE_RANGE.0,
                move |_, cx| {
                    let _ = dec.update(cx, |page, cx| page.step_font_size(false, cx));
                },
                p,
            ))
            .child(div().w(px(4.0)).flex_shrink_0())
            .child(square_button(
                "settings_font_size_inc",
                IconName::Add,
                "Increase font size (1 pt)",
                size < FONT_SIZE_RANGE.1,
                move |_, cx| {
                    let _ = inc.update(cx, |page, cx| page.step_font_size(true, cx));
                },
                p,
            ))
            .child(div().w(px(16.0)).flex_shrink_0())
            .child(sample)
            .into_any_element()
    }

    /// One `_stepperRow`.
    fn render_stepper(&self, stepper: Stepper, p: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.stored;
        let this = cx.weak_entity();
        let reset = stepper.reset().map(|(_, id)| {
            let this = cx.weak_entity();
            reset_button(
                id,
                move |_, cx| {
                    let _ = this.update(cx, |page, cx| page.reset_stepper(stepper, cx));
                },
                &self.taps,
                p,
            )
        });
        step_row(
            StepRow {
                id: stepper.id(),
                label: stepper.label(),
                value: stepper.text(s),
                can_down: stepper.can_down(s),
                can_up: stepper.can_up(s),
                hint: stepper.hint(s),
            },
            move |up, _, cx| {
                let _ = this.update(cx, |page, cx| page.step(stepper, up, cx));
            },
            reset,
            p,
        )
        .into_any_element()
    }

    /// `_buildStatusBarFontSizeRow`.
    fn render_status_bar_font_size_row(&self, p: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let size = self.stored.status_bar_font_size;
        let (dec, inc) = (cx.weak_entity(), cx.weak_entity());
        div()
            .debug_selector(|| "settings_status_bar_font_size_row".to_string())
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .child(row_label("Status Bar Font Size:", p))
            .child(square_button(
                "settings_status_bar_font_size_dec",
                IconName::Remove,
                "Decrease status bar font size (0.5 pt)",
                size > STATUS_BAR_FONT_SIZE_MIN,
                move |_, cx| {
                    let _ = dec.update(cx, |page, cx| page.step_status_bar_font_size(false, cx));
                },
                p,
            ))
            .child(
                div()
                    .mx(px(8.0))
                    .w(px(56.0))
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .text_size(px(12.0))
                    .text_color(p.primary_text().hsla())
                    .child(status_bar_font_size_text(&self.stored)),
            )
            .child(square_button(
                "settings_status_bar_font_size_inc",
                IconName::Add,
                "Increase status bar font size (0.5 pt)",
                size < STATUS_BAR_FONT_SIZE_MAX,
                move |_, cx| {
                    let _ = inc.update(cx, |page, cx| page.step_status_bar_font_size(true, cx));
                },
                p,
            ))
            .into_any_element()
    }

    /// `_buildLocalShellRow`.
    fn render_local_shell(&self, p: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (browse, reset) = (cx.weak_entity(), cx.weak_entity());
        let is_default = self.stored.local_shell.is_empty();
        let note_colour = if self.shell_note.missing { p.error } else { p.muted() };
        // Dart's field is 30 px high (an 18 px line and 10 px of
        // `contentPadding` each way, less the 8 px of compact density)
        // with the text 10 px in.
        let field = div()
            .debug_selector(|| "settings_local_shell_field".to_string())
            .flex_1()
            .min_w_0()
            // Dart names `Courier`, which Windows draws as Courier New (as
            // in the status bar).
            .font_family(crate::theme::MONO)
            .child(text_field(&self.local_shell.input).compact().padding(0.5, 1.5).text_size(12.0));
        div()
            .py(px(8.0))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(div().text_size(px(12.0)).text_color(p.primary_text().hsla()).child("Local shell"))
            .child(space(6.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(field)
                    .child(div().w(px(8.0)).flex_shrink_0())
                    .child(outlined_button(
                        "settings_local_shell_browse",
                        Some(IconName::FolderOpen),
                        "Browse…",
                        move |_, cx| {
                            let _ = browse.update(cx, |page, cx| page.browse_shell(cx));
                        },
                        &self.taps,
                        p,
                    ))
                    .when(!is_default, |d| {
                        d.child(div().w(px(8.0)).flex_shrink_0()).child(text_button(
                            "settings_local_shell_reset",
                            "Use Default",
                            // The button goes away: the page has the keyboard.
                            move |window, cx| {
                                let _ = reset.update(cx, |page, cx| {
                                    window.focus(&page.focus, cx);
                                    page.reset_shell(cx);
                                });
                            },
                            &self.taps,
                            p,
                        ))
                    }),
            )
            .child(space(4.0))
            .child(note(self.shell_note.text.clone(), p).text_color(note_colour.hsla()))
            .child(
                note("Applies to local tabs opened after the change. %VARIABLES% are expanded.", p)
                    .debug_selector(|| "settings_local_shell_hint".to_string()),
            )
            .into_any_element()
    }

    /// `_buildLogsFolderRow` and `_buildSessionsFolderRow`.
    fn render_folder_row(&self, setting: FolderSetting, lines: TileLines, p: &AppPalette, cx: &mut Context<Self>) -> Div {
        let (choose, reset) = (cx.weak_entity(), cx.weak_entity());
        let (folder, is_default) = self.folder_in_use(setting);
        let (key, choose_id, reset_id, title) = match setting {
            FolderSetting::Logs => ("settings_logs_folder", "settings_logs_folder_choose", "settings_logs_folder_reset", "Logs folder"),
            FolderSetting::Sessions => (
                "settings_sessions_folder",
                "settings_sessions_folder_choose",
                "settings_sessions_folder_reset",
                "Sessions folder",
            ),
            FolderSetting::Runbooks => ("settings_runbook_folder", "settings_runbook_folder_choose", "settings_runbook_folder_reset", "Runbook folder"),
        };
        folder_row(
            FolderRow { key, choose: choose_id, reset: reset_id, title, folder, is_default, lines },
            move |_, cx| {
                let _ = choose.update(cx, |page, cx| page.choose_folder(setting, cx));
            },
            // The button goes away: the page has the keyboard.
            move |window, cx| {
                let _ = reset.update(cx, |page, cx| {
                    window.focus(&page.focus, cx);
                    page.set_folder(setting, String::new(), cx);
                });
            },
            &self.taps,
            p,
        )
    }

    /// The two buttons of the last section, 12 px apart.
    fn render_export_import(&self, p: &AppPalette, cx: &mut Context<Self>) -> Div {
        let (export, import) = (cx.weak_entity(), cx.weak_entity());
        div()
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .child(filled_button(
                "settings_export_sessions",
                IconName::FileUploadOutlined,
                "Export Sessions to JSON",
                move |_, cx| {
                    let _ = export.update(cx, |page, cx| page.export_sessions(cx));
                },
                &self.taps,
                p,
            ))
            .child(div().w(px(12.0)).flex_shrink_0())
            .child(accent_outlined_button(
                "settings_import_sessions",
                IconName::FileDownloadOutlined,
                "Import Sessions from JSON",
                move |_, cx| {
                    let _ = import.update(cx, |page, cx| page.import_sessions(cx));
                },
                &self.taps,
                p,
            ))
    }

    /// The `ListTile` of Keyboard Shortcuts & Assistance: a title, a note, and
    /// the outlined button at the right.
    fn render_shortcuts_tile(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = cx.global::<Theme>().palette();
        div()
            .debug_selector(|| "settings_shortcuts_tile".to_string())
            .min_h(px(72.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(12.0)).text_color(p.primary_text().hsla()).child("View All Keyboard Shortcuts"))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(p.muted().hsla())
                            .child("See shortcuts for navigation, terminal workspace, sessions, and explorer"),
                    ),
            )
            .child(outlined_small_button(
                "settings_view_shortcuts",
                IconName::KeyboardOutlined,
                "View Shortcuts (F1)",
                |window, cx| {
                    window.defer(cx, |window, cx| {
                        ShortcutsDialog::open(window, cx);
                    });
                },
                &self.taps,
                p,
            ))
    }

    /// The "Show send progress" tile of the Runbooks section.
    fn render_send_progress_tile(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = cx.global::<Theme>().palette();
        let checked = self.stored.nexus_runbook_show_send_progress;
        let this = cx.weak_entity();
        let box_this = this.clone();
        div()
            .id("settings-send-progress-tile")
            .debug_selector(|| "settings_send_progress_tile".to_string())
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| {
                let _ = this.update(cx, |page, cx| page.toggle_send_progress(cx));
            })
            .child(div().debug_selector(|| "settings_send_progress".to_string()).child(
                checkbox("settings-send-progress-box", checked).on_change(move |_, _, cx| {
                    cx.stop_propagation();
                    let _ = box_this.update(cx, |page, cx| page.toggle_send_progress(cx));
                }),
            ))
            .child(
                div()
                    .debug_selector(|| "settings_send_progress_label".to_string())
                    .ml(px(16.0))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(p.primary_text().hsla())
                            .child("Show send progress"),
                    )
                    .child(
                        div().text_size(px(11.0)).text_color(p.muted().hsla()).child(
                            "Dim the window and show each line while a script cell is being sent. When off, the cell shows that it is sending and then when and where it was sent.",
                        ),
                    ),
            )
    }
    fn render_notifications_tile(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.render_noted_tile(
            "settings_transfer_notifications",
            self.stored.transfer_notifications,
            "Desktop notifications for file transfers",
            "Only while NexusFX is in the background: when a copy/move longer than 10 s finishes, any transfer fails, or a name conflict needs your decision.",
            Self::toggle_transfer_notifications,
            cx,
        )
    }

    fn render_agent_sounds_tile(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.render_noted_tile(
            "settings_agent_sounds",
            self.stored.agent_sounds,
            "Sounds from agents",
            "When an agent needs your answer, and when one finishes while you are not looking at it.",
            Self::toggle_agent_sounds,
            cx,
        )
    }

    /// `CheckboxListTile` with a subtitle (dense, leading box): the whole
    /// line toggles.
    fn render_noted_tile(
        &self,
        name: &'static str,
        checked: bool,
        title: &'static str,
        note: &'static str,
        toggle: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = cx.global::<Theme>().palette();
        let this = cx.weak_entity();
        let box_this = this.clone();
        div()
            .id(SharedString::from(format!("{name}_tile")))
            .debug_selector(move || format!("{name}_tile"))
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| {
                let _ = this.update(cx, toggle);
            })
            .child(div().debug_selector(move || name.to_string()).child(
                checkbox(SharedString::from(format!("{name}_box")), checked).on_change(move |_, _, cx| {
                    cx.stop_propagation();
                    let _ = box_this.update(cx, toggle);
                }),
            ))
            .child(
                div()
                    .debug_selector(move || format!("{name}_label"))
                    .ml(px(16.0))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(12.0)).text_color(p.primary_text().hsla()).child(title))
                    .child(div().text_size(px(11.0)).text_color(p.muted().hsla()).child(note)),
            )
    }

    /// `CheckboxListTile` (dense, leading box): the whole line toggles.
    fn render_startup_tile(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = cx.global::<Theme>().palette();
        let checked = self.stored.show_session_dialog_at_startup;
        let this = cx.weak_entity();
        let box_this = this.clone();
        div()
            .id("settings-startup-tile")
            .debug_selector(|| "settings_startup_tile".to_string())
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| {
                let _ = this.update(cx, |page, cx| page.toggle_show_sessions_at_startup(cx));
            })
            .child(div().debug_selector(|| "settings_show_sessions_at_startup".to_string()).child(
                checkbox("settings-startup-box", checked).on_change(move |_, _, cx| {
                    // The line around the box must not toggle a second time.
                    cx.stop_propagation();
                    let _ = box_this.update(cx, |page, cx| page.toggle_show_sessions_at_startup(cx));
                }),
            ))
            .child(
                div()
                    .debug_selector(|| "settings_show_sessions_at_startup_label".to_string())
                    .ml(px(16.0))
                    .flex_1()
                    .text_size(px(12.0))
                    .text_color(p.primary_text().hsla())
                    .child("Show Sessions Manager dialog at startup"),
            )
    }
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        if std::mem::take(&mut self.fields_stale) {
            self.sync_fields(window, cx);
        }
        let tile = tile_lines(tile_font(window));
        let content = div()
            .p(px(24.0))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.primary_text().hsla())
                    .child("Application & Terminal Settings"),
            )
            .child(space(16.0))
            .child(section_title("Theme & Font", p))
            .child(space(12.0))
            .child(control_row("App Theme:", "settings_app_theme", self.app_theme.clone(), p))
            .child(space(12.0))
            .child(control_row("Terminal Theme:", "settings_terminal_theme", self.terminal_theme.clone(), p))
            .child(space(12.0))
            .child(control_row("Terminal Font:", "settings_terminal_font", self.terminal_font.clone(), p))
            .child(space(12.0))
            .child(self.render_font_size_row(p, cx))
            .child(space(12.0))
            .children(Stepper::ALL.map(|stepper| self.render_stepper(stepper, p, cx)))
            // Dart's field is 42 px high: an 18 px line and the theme's
            // 16 px `contentPadding` each way, less the 8 px Flutter's
            // compact density takes off a field on Windows. Its text starts
            // 16 px in. The library's compact input is 24 px high and pads
            // 8 px itself, and the 1.5 px outline is drawn over the padding.
            .child(control_row(
                "Interface Font:",
                "settings_interface_font",
                text_field(&self.interface_font.input).compact().padding(6.5, 7.5).text_size(12.0),
                p,
            ))
            .child(space(8.0))
            // In Dart this row closes the tab beacon section, which is not
            // here.
            .child(self.render_status_bar_font_size_row(p, cx))
            .child(space(24.0))
            .child(section_title("Session Tabs", p))
            .child(space(8.0))
            .child(note("Berlaku untuk semua tab: Nexus, File Explorer, dan Nexus Notebook.", p))
            .child(space(2.0))
            .child(note(tab_style_note(self.stored.nexus_tab_style), p))
            .child(space(14.0))
            .child(control_row("Tab Style:", "settings_nexus_tab_style", self.tab_style.clone(), p))
            .child(space(10.0))
            .child(control_row("Tab Width:", "settings_nexus_tab_width", self.tab_width.clone(), p))
            .child(space(24.0))
            .child(section_title("Runbooks", p))
            .child(self.render_folder_row(FolderSetting::Runbooks, tile, p, cx))
            .child(self.render_send_progress_tile(cx))
            .child(space(24.0))
            .child(self.render_notebook_typography(p, cx))
            .child(space(24.0))
            .child(section_title("Local Terminal", p))
            .child(self.render_local_shell(p, cx))
            .child(space(24.0))
            .child(section_title("Logs", p))
            .child(self.render_folder_row(FolderSetting::Logs, tile, p, cx))
            .child(self.render_folder_row(FolderSetting::Sessions, tile, p, cx))
            // Dart's sentence begins `app.log and session logs`; this app
            // writes no `app.log`.
            .child(
                note("Session logs (nexus/<date>/). Logs already written stay where they are.", p)
                    .debug_selector(|| "settings_logs_note".to_string()),
            )
            .child(space(24.0))
            .child(section_title("Startup & Sessions", p))
            .child(self.render_startup_tile(cx))
            .child(space(24.0))
            .child(section_title("Agents", p))
            .child(self.render_agent_sounds_tile(cx))
            .child(space(24.0))
            .child(section_title("File Transfers", p))
            .child(self.render_notifications_tile(cx))
            .child(space(24.0))
            .child(section_title("Keyboard Shortcuts & Assistance", p))
            .child(self.render_shortcuts_tile(cx))
            .child(space(24.0))
            .child(section_title("Export / Import Sessions", p))
            .child(space(8.0))
            .child(self.render_export_import(p, cx));
        // `SingleChildScrollView`.
        let page = div()
            .debug_selector(|| "settings_page".to_string())
            .id("settings-page")
            .track_focus(&self.focus)
            // Before a button hears of the press: on the page…
            .capture_any_mouse_down({
                let taps = self.taps.clone();
                move |_, _, _| taps.forget()
            })
            // …and anywhere else in the window.
            .on_mouse_down_out({
                let taps = self.taps.clone();
                move |_, _, _| taps.forget()
            })
            .on_mouse_move({
                let taps = self.taps.clone();
                move |moved, _, _| taps.moved(moved.position)
            })
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(content);
        div().size_full().relative().child(page).child(reveal_in(&self.focus, &self.scroll))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::items::PaletteEntry;
    use crate::theme::InterfaceFont;
    use crate::shell::root::Root;
    use crate::shell::root::test_support::{modal_count, press_and_release, root_window_with};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nexus_core::paths::AppPaths;

    const SELECTORS: [&str; 8] = [
        "settings_page",
        "settings_app_theme",
        "settings_terminal_theme",
        "settings_terminal_font",
        "settings_nexus_tab_style",
        "settings_nexus_tab_width",
        "settings_show_sessions_at_startup",
        "settings_show_sessions_at_startup_label",
    ];

    /// A window with the Settings page shown.
    fn shown(cx: &mut TestAppContext) -> (Entity<Root>, Entity<SettingsPage>, &mut VisualTestContext) {
        shown_with(cx, |_| {})
    }

    fn shown_with(
        cx: &mut TestAppContext,
        prepare: impl FnOnce(&AppPaths),
    ) -> (Entity<Root>, Entity<SettingsPage>, &mut VisualTestContext) {
        let (root, cx) = root_window_with(cx, prepare);
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        let page = root.read_with(cx, |r, _| r.settings_page().clone());
        (root, page, cx)
    }

    fn stored(root: &Entity<Root>, cx: &mut VisualTestContext) -> Settings {
        root.read_with(cx, |r, _| r.workspace().settings().lock().unwrap().get().clone())
    }

    fn settings_file(root: &Entity<Root>, cx: &mut VisualTestContext) -> std::path::PathBuf {
        root.read_with(cx, |r, _| r.workspace().paths().settings_file())
    }

    fn file(root: &Entity<Root>, cx: &mut VisualTestContext) -> String {
        std::fs::read_to_string(settings_file(root, cx)).unwrap_or_default()
    }

    /// Scrolls the page, down or up, until `selector` is all in it: what
    /// is beyond the window's edge cannot be clicked.
    fn scroll_to(selector: &'static str, cx: &mut VisualTestContext) {
        use gpui::{ScrollDelta, ScrollEvent, point};
        let Some(page) = cx.debug_bounds("settings_page") else { return };
        let target = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn"));
        let by = if target.bottom() > page.bottom() {
            -(target.bottom() - page.bottom() + px(8.0))
        } else if target.top() < page.top() {
            page.top() - target.top() + px(8.0)
        } else {
            return;
        };
        cx.simulate_event(ScrollEvent { position: page.center(), delta: ScrollDelta::Pixels(point(px(0.0), by)), ..Default::default() });
        cx.run_until_parked();
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        scroll_to(selector, cx);
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    fn toast(root: &Entity<Root>, cx: &mut VisualTestContext) -> Option<String> {
        root.read_with(cx, |r, _| r.toast_text().map(|t| t.to_string()))
    }

    /// What each dropdown shows, in the order of the page.
    fn shown_labels(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> [Option<String>; 5] {
        page.read_with(cx, |p, cx| {
            [
                p.app_theme.read(cx).current_label(),
                p.terminal_theme.read(cx).current_label(),
                p.terminal_font.read(cx).current_label(),
                p.tab_style.read(cx).current_label(),
                p.tab_width.read(cx).current_label(),
            ]
        })
    }

    fn label(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    #[gpui::test]
    fn the_page_replaces_the_placeholder(cx: &mut TestAppContext) {
        let (root, cx) = root_window_with(cx, |_| {});
        cx.run_until_parked();
        // Another page is up: nothing of this one is drawn.
        assert!(cx.debug_bounds("settings_page").is_none());

        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        for selector in SELECTORS {
            assert!(cx.debug_bounds(selector).is_some(), "{selector}");
        }
        for section in ["settings_section:Theme & Font", "settings_section:Session Tabs", "settings_section:Startup & Sessions"] {
            assert!(cx.debug_bounds(section).is_some(), "{section}");
        }

        // A label of 140 px and a control of 280 px, 24 px from the edge.
        let page = cx.debug_bounds("settings_page").unwrap();
        let mut last_bottom = page.top();
        for selector in &SELECTORS[1..6] {
            let control = cx.debug_bounds(selector).unwrap();
            assert_eq!(control.size.width, px(280.0), "{selector}");
            assert_eq!(control.left() - page.left(), px(24.0 + 140.0), "{selector}");
            assert!(control.top() >= last_bottom, "{selector} is under the row before it");
            last_bottom = control.bottom();
        }
        // The line under a section title runs across the page.
        let section = cx.debug_bounds("settings_section:Theme & Font").unwrap();
        assert_eq!(section.size.width, page.size.width - px(48.0));
        let tile = cx.debug_bounds("settings_show_sessions_at_startup").unwrap();
        assert!(tile.top() >= last_bottom);
        assert_eq!(tile.left() - page.left(), px(24.0));
    }

    #[gpui::test]
    fn the_dropdowns_show_what_is_stored(cx: &mut TestAppContext) {
        let (_root, page, cx) = shown(cx);
        // The window of the tests is on Dracula; the rest are the defaults.
        assert_eq!(
            shown_labels(&page, cx),
            [label("Dracula"), label("Follow App Theme"), label("JetBrains Mono"), label("Attached"), label("Fixed 200 px")]
        );
        assert_eq!(tab_widths(), [0, 140, 160, 180, 200, 240, 280]);
    }

    #[gpui::test]
    fn picking_a_tab_style_saves_it_and_explains_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_tab_style(TabStyle::Classic, cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_tab_style, TabStyle::Classic);
        assert!(file(&root, cx).contains("nexus_tab_style: \"classic\"\n"), "{}", file(&root, cx));
        assert_eq!(shown_labels(&page, cx)[3], label("Classic"));
        // The sentence under the title is the one of the stored style.
        assert_eq!(page.read_with(cx, |p, _| p.stored.nexus_tab_style), TabStyle::Classic);
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn picking_a_tab_width_saves_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_tab_width(160, cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_tab_width, 160);
        assert!(file(&root, cx).contains("nexus_tab_width: 160\n"));
        assert_eq!(shown_labels(&page, cx)[4], label("Fixed 160 px"));

        page.update(cx, |p, cx| p.pick_tab_width(0, cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_tab_width, 0);
        assert_eq!(shown_labels(&page, cx)[4], label("Auto (fit label)"));
    }

    #[gpui::test]
    fn picking_a_terminal_theme_recolours_and_saves(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_terminal_theme(TerminalThemeMode::MatrixGreen, cx));
        cx.run_until_parked();
        let (app, mode) = cx.update(|_, cx| (cx.global::<Theme>().app, cx.global::<Theme>().terminal_mode));
        assert_eq!((app, mode), (AppTheme::Dracula, TerminalThemeMode::MatrixGreen));
        assert_eq!(stored(&root, cx).nexus_terminal_theme_mode, TerminalThemeMode::MatrixGreen);
        assert!(file(&root, cx).contains("nexus_terminal_theme_mode: \"matrixGreen\"\n"));
        assert_eq!(shown_labels(&page, cx)[1], label("Matrix Green"));
    }

    #[gpui::test]
    fn picking_an_app_theme_goes_through_the_root(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_app_theme(AppTheme::Nord, cx));
        cx.run_until_parked();
        let (app, mode) = cx.update(|_, cx| (cx.global::<Theme>().app, cx.global::<Theme>().terminal_mode));
        assert_eq!((app, mode), (AppTheme::Nord, TerminalThemeMode::FollowAppTheme));
        assert_eq!(stored(&root, cx).app_theme, AppTheme::Nord);
        assert!(file(&root, cx).contains("app_theme: \"nord\"\n"));
        assert_eq!(shown_labels(&page, cx)[0], label("Nord"));
    }

    #[gpui::test]
    fn picking_a_terminal_font_saves_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.pick_terminal_font(TerminalFontFamily::Consolas, cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_terminal_font_family, TerminalFontFamily::Consolas);
        assert!(file(&root, cx).contains("nexus_terminal_font_family: \"consolas\"\n"), "{}", file(&root, cx));
        assert_eq!(shown_labels(&page, cx)[2], label("Consolas"));
    }

    #[gpui::test]
    fn a_pick_through_the_dropdown_itself(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        click("settings_nexus_tab_style", cx);
        assert_eq!(modal_count(&root, cx), 1);
        cx.simulate_input("attached");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
        assert_eq!(stored(&root, cx).nexus_tab_style, TabStyle::Attached);
        assert_eq!(shown_labels(&page, cx)[3], label("Attached"));

        // Escape closes a list and picks nothing.
        for selector in &SELECTORS[1..6] {
            click(selector, cx);
            assert_eq!(modal_count(&root, cx), 1, "{selector}");
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert_eq!(modal_count(&root, cx), 0, "{selector}");
        }
        // Each box opens its own list: a name only that list holds.
        for (selector, typed) in [
            ("settings_app_theme", "gruvbox"),
            ("settings_terminal_theme", "matrix"),
            ("settings_terminal_font", "consolas"),
            ("settings_nexus_tab_width", "240"),
        ] {
            click(selector, cx);
            cx.simulate_input(typed);
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
            assert_eq!(modal_count(&root, cx), 0, "{selector}");
        }
        let s = stored(&root, cx);
        assert_eq!(
            (s.app_theme, s.nexus_terminal_theme_mode, s.nexus_terminal_font_family, s.nexus_tab_width, s.nexus_tab_style),
            (AppTheme::GruvboxDark, TerminalThemeMode::MatrixGreen, TerminalFontFamily::Consolas, 240, TabStyle::Attached)
        );
        assert_eq!(cx.update(|_, cx| cx.global::<Theme>().app), AppTheme::GruvboxDark);
        assert_eq!(
            shown_labels(&page, cx),
            [label("Gruvbox Dark"), label("Matrix Green"), label("Consolas"), label("Attached"), label("Fixed 240 px")]
        );
    }

    // The Sessions dialog has the same box and writes the file itself. A
    // click sets what the box does not show (Dart's `onChanged` gets the
    // value clicked), whatever the file holds by then.
    #[gpui::test]
    fn a_click_on_the_startup_box_sets_what_it_does_not_show(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let store = root.read_with(cx, |r, _| r.workspace().settings());
        SettingsStore::update_blocking(&store, |s| s.show_session_dialog_at_startup = false).unwrap();
        assert!(page.read_with(cx, |p, _| p.stored.show_session_dialog_at_startup), "the box still shows the tick");

        click("settings_show_sessions_at_startup", cx);
        assert!(!stored(&root, cx).show_session_dialog_at_startup);
        assert!(!page.read_with(cx, |p, _| p.stored.show_session_dialog_at_startup));
    }

    #[gpui::test]
    fn the_shortcuts_button_opens_the_dialog(cx: &mut TestAppContext) {
        let (root, _page, cx) = shown(cx);
        let b = |selector: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector}"));
        // After File Transfers, 24 px under its tile, the note under the title.
        assert_eq!(b("settings_section:Keyboard Shortcuts & Assistance", cx).top() - b("settings_transfer_notifications_tile", cx).bottom(), px(24.0));
        let button = b("settings_view_shortcuts", cx);
        assert!(button.left() > b("settings_shortcuts_tile", cx).center().x, "the button is at the right");
        click("settings_view_shortcuts", cx);
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        assert!(cx.debug_bounds("shortcuts_dialog").is_some());
    }

    #[gpui::test]
    fn the_transfer_notifications_box_is_on_and_its_box_and_line_toggle_and_save(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert!(stored(&root, cx).transfer_notifications, "on by default, as in Dart");
        // Between Startup & Sessions and the export buttons, with the note under the title.
        let b = |selector: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector}"));
        assert!(b("settings_startup_tile", cx).bottom() < b("settings_section:File Transfers", cx).top());
        click("settings_transfer_notifications", cx);
        assert!(!stored(&root, cx).transfer_notifications);
        assert!(!page.read_with(cx, |p, _| p.stored.transfer_notifications));
        click("settings_transfer_notifications_label", cx);
        assert!(stored(&root, cx).transfer_notifications, "the line toggles too");
        click("settings_transfer_notifications_label", cx);
        assert!(!stored(&root, cx).transfer_notifications);
        // It is the key Dart writes, and the startup box is not touched.
        let text = std::fs::read_to_string(root.read_with(cx, |r, _| r.workspace().paths().settings_file())).unwrap();
        assert!(text.contains("transfer_notifications: false"), "{text}");
        assert!(stored(&root, cx).show_session_dialog_at_startup);
    }

    #[gpui::test]
    fn the_agent_sounds_box_is_on_and_its_box_and_line_toggle_and_save(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert!(stored(&root, cx).agent_sounds, "on by default, as in herdr");
        let b = |selector: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector}"));
        assert_eq!(b("settings_section:Agents", cx).top() - b("settings_startup_tile", cx).bottom(), px(24.0));
        assert_eq!(b("settings_section:File Transfers", cx).top() - b("settings_agent_sounds_tile", cx).bottom(), px(24.0));
        click("settings_agent_sounds", cx);
        assert!(!stored(&root, cx).agent_sounds);
        assert!(!page.read_with(cx, |p, _| p.stored.agent_sounds));
        click("settings_agent_sounds_label", cx);
        assert!(stored(&root, cx).agent_sounds, "the line toggles too");
        assert!(stored(&root, cx).transfer_notifications, "the other box is not touched");
    }

    #[gpui::test]
    fn the_startup_checkbox_and_its_label_toggle_and_save(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert!(stored(&root, cx).show_session_dialog_at_startup);

        click("settings_show_sessions_at_startup", cx);
        assert!(!stored(&root, cx).show_session_dialog_at_startup);
        assert!(file(&root, cx).contains("show_session_dialog_at_startup: false\n"));
        assert!(!page.read_with(cx, |p, _| p.stored.show_session_dialog_at_startup));

        click("settings_show_sessions_at_startup_label", cx);
        assert!(stored(&root, cx).show_session_dialog_at_startup);
        assert!(file(&root, cx).contains("show_session_dialog_at_startup: true\n"));

        click("settings_show_sessions_at_startup_label", cx);
        assert!(!stored(&root, cx).show_session_dialog_at_startup);

        // Space on the box, which the click focused: pressed and let go.
        click("settings_show_sessions_at_startup", cx);
        assert!(stored(&root, cx).show_session_dialog_at_startup);
        press_and_release(cx, "space");
        assert!(!stored(&root, cx).show_session_dialog_at_startup);
        press_and_release(cx, "space");
        assert!(stored(&root, cx).show_session_dialog_at_startup);
        // The shortcuts of the window still work from there.
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sidebar").is_some());

        // Two toggles asked for before the first write has ended are two.
        page.update(cx, |p, cx| {
            p.toggle_show_sessions_at_startup(cx);
            p.toggle_show_sessions_at_startup(cx);
        });
        cx.run_until_parked();
        assert!(stored(&root, cx).show_session_dialog_at_startup);
        page.update(cx, |p, cx| p.toggle_show_sessions_at_startup(cx));
        cx.run_until_parked();
        assert!(!stored(&root, cx).show_session_dialog_at_startup);
    }

    #[gpui::test]
    fn a_theme_picked_in_the_palette_shows_in_the_dropdown(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        root.update_in(cx, |r, window, cx| r.run_palette_entry(PaletteEntry::SetTheme(AppTheme::Nord), window, cx));
        cx.run_until_parked();
        assert_eq!(shown_labels(&page, cx)[0], label("Nord"));
        assert_eq!(stored(&root, cx).app_theme, AppTheme::Nord);
    }

    #[gpui::test]
    fn showing_the_page_reads_the_store_again(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        // Changed while the page is away, by something that is not the page.
        let store = root.read_with(cx, |r, _| r.workspace().settings());
        SettingsStore::update_blocking(&store, |s| {
            s.nexus_tab_style = TabStyle::Classic;
            s.show_session_dialog_at_startup = false;
        })
        .unwrap();
        assert_eq!(shown_labels(&page, cx)[3], label("Attached"));

        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        assert_eq!(shown_labels(&page, cx)[3], label("Classic"));
        assert!(!page.read_with(cx, |p, _| p.stored.show_session_dialog_at_startup));

        // The same through Alt+3 and Alt+4 (`ShowPage`, `ToggleSettings`).
        cx.simulate_keystrokes("alt-2");
        SettingsStore::update_blocking(&store, |s| s.nexus_tab_width = 240).unwrap();
        cx.simulate_keystrokes("alt-4");
        cx.run_until_parked();
        assert_eq!(shown_labels(&page, cx)[4], label("Fixed 240 px"));
    }

    #[gpui::test]
    fn global_shortcuts_work_on_the_settings_page(cx: &mut TestAppContext) {
        let (root, _page, cx) = shown(cx);
        assert!(cx.debug_bounds("sidebar").is_none());
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sidebar").is_some());

        // Also after a list was open and after a click on the page.
        click("settings_nexus_tab_style", cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 0);
        click("settings_show_sessions_at_startup_label", cx);
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert!(cx.debug_bounds("sidebar").is_none());
        // Alt+4 leaves the page again.
        cx.simulate_keystrokes("alt-4");
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings_page").is_none());
    }

    // Review Focus 1.
    #[gpui::test]
    fn a_settings_file_that_failed_to_load_refuses_every_change(cx: &mut TestAppContext) {
        const BROKEN: &[u8] = b":\n  - [";
        const REFUSED: &str = "Settings were not saved: settings file failed to load and is kept untouched";
        let (root, page, cx) = shown_with(cx, |paths| {
            std::fs::create_dir_all(paths.settings_file().parent().unwrap()).unwrap();
            std::fs::write(paths.settings_file(), BROKEN).unwrap();
        });
        let path = settings_file(&root, cx);
        let before = shown_labels(&page, cx);
        assert_eq!(before[3], label("Attached"));

        // Through the list itself, which shows its pick before it is saved.
        click("settings_nexus_tab_style", cx);
        cx.simulate_input("classic");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(toast(&root, cx).as_deref(), Some(REFUSED));
        assert_eq!(std::fs::read(&path).unwrap(), BROKEN);
        assert_eq!(shown_labels(&page, cx), before);

        // The app theme stays the one on screen, the terminals keep their
        // colours, and the box stays ticked.
        page.update(cx, |p, cx| {
            p.pick_app_theme(AppTheme::Nord, cx);
            p.pick_terminal_theme(TerminalThemeMode::MatrixGreen, cx);
            p.pick_terminal_font(TerminalFontFamily::Consolas, cx);
            p.pick_tab_width(280, cx);
        });
        click("settings_show_sessions_at_startup", cx);
        click("settings_show_sessions_at_startup_label", cx);
        cx.run_until_parked();
        let (app, mode) = cx.update(|_, cx| (cx.global::<Theme>().app, cx.global::<Theme>().terminal_mode));
        assert_eq!((app, mode), (AppTheme::Dracula, TerminalThemeMode::FollowAppTheme));
        assert_eq!(shown_labels(&page, cx), before);
        assert!(page.read_with(cx, |p, _| p.stored.show_session_dialog_at_startup));
        assert_eq!(std::fs::read(&path).unwrap(), BROKEN);
        assert_eq!(stored(&root, cx), Settings::default());
    }

    /// Puts `change` into the store and has the page read it, as when the
    /// page comes up.
    fn store_and_sync(
        root: &Entity<Root>,
        page: &Entity<SettingsPage>,
        cx: &mut VisualTestContext,
        change: impl Fn(&mut Settings),
    ) {
        let store = root.read_with(cx, |r, _| r.workspace().settings());
        SettingsStore::update_blocking(&store, change).unwrap();
        page.update(cx, |p, cx| p.sync_from_store(cx));
        cx.run_until_parked();
    }

    /// From now on the disk refuses every write of the settings file.
    fn refuse_writes(root: &Entity<Root>, cx: &mut VisualTestContext) {
        let path = settings_file(root, cx);
        let _ = std::fs::remove_file(&path);
        std::fs::create_dir_all(&path).unwrap();
    }

    fn text_of(page: &Entity<SettingsPage>, stepper: Stepper, cx: &mut VisualTestContext) -> String {
        page.read_with(cx, |p, _| stepper.text(&p.stored))
    }

    #[gpui::test]
    fn the_stepper_rows_are_darts(cx: &mut TestAppContext) {
        let (_root, page, cx) = shown(cx);
        let rows: Vec<_> = Stepper::ALL.iter().map(|s| (s.id(), s.label(), s.range(), text_of(&page, *s, cx))).collect();
        assert_eq!(
            rows,
            [
                ("zoom", "Zoom:", (0.5, 2.0, 0.1), "100%".to_string()),
                ("font_weight", "Font Weight:", (100.0, 900.0, 100.0), "400".to_string()),
                ("line_height", "Line Height:", (0.8, 2.0, 0.05), "125%".to_string()),
                ("cell_width", "Cell Width:", (0.8, 1.5, 0.05), "100%".to_string()),
                ("scroll_speed", "Scroll Speed:", (0.25, 4.0, 0.25), "100%".to_string()),
            ]
        );
        // Under the Terminal Font row, in this order, each a label, "−",
        // 52 px of value and "+".
        let page_bounds = cx.debug_bounds("settings_page").unwrap();
        let mut last_bottom = cx.debug_bounds("settings_font_size").unwrap().bottom();
        for (minus, value, plus) in [
            ("settings_zoom_minus", "settings_zoom_value", "settings_zoom_plus"),
            ("settings_font_weight_minus", "settings_font_weight_value", "settings_font_weight_plus"),
            ("settings_line_height_minus", "settings_line_height_value", "settings_line_height_plus"),
            ("settings_cell_width_minus", "settings_cell_width_value", "settings_cell_width_plus"),
            ("settings_scroll_speed_minus", "settings_scroll_speed_value", "settings_scroll_speed_plus"),
        ] {
            let (minus, value, plus) =
                (cx.debug_bounds(minus).unwrap(), cx.debug_bounds(value).unwrap(), cx.debug_bounds(plus).unwrap());
            assert_eq!(minus.left() - page_bounds.left(), px(24.0 + 140.0));
            assert_eq!((minus.size.width, minus.size.height), (px(32.0), px(32.0)));
            assert_eq!(value.left(), minus.right());
            assert_eq!(value.size.width, px(52.0));
            assert_eq!(plus.left(), value.right());
            assert!(minus.top() >= last_bottom);
            last_bottom = minus.bottom();
        }
        let status = cx.debug_bounds("settings_status_bar_font_size_dec").unwrap();
        assert!(status.top() >= last_bottom);
        assert!(cx.debug_bounds("settings_section:Session Tabs").unwrap().top() > status.bottom());
    }

    // `_stepperRow(id: 'zoom', ...)`: 50 % to 200 % in steps of 10 %, with
    // a `Reset` to 100 % between "+" and the hint.
    #[gpui::test]
    fn the_zoom_row_steps_saves_and_resets(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let (plus, reset, hint) = (
            cx.debug_bounds("settings_zoom_plus").unwrap(),
            cx.debug_bounds("settings_zoom_reset").unwrap(),
            cx.debug_bounds("settings_zoom_hint").unwrap(),
        );
        assert_eq!((reset.left(), reset.size.height, hint.left() - reset.right()), (plus.right(), px(32.0), px(12.0)));
        assert_eq!(page.read_with(cx, |p, _| Stepper::Zoom.hint(&p.stored)), label("Everything: terminals, panels, text."));
        // No other row has a `Reset`.
        assert!(Stepper::ALL.iter().all(|s| s.reset().is_some() == (*s == Stepper::Zoom)));

        click("settings_zoom_plus", cx);
        click("settings_zoom_plus", cx);
        assert_eq!((stored(&root, cx).ui_zoom, text_of(&page, Stepper::Zoom, cx)), (1.2, "120%".to_string()));
        assert!(file(&root, cx).contains("ui_zoom: 1.2\n"), "{}", file(&root, cx));
        click("settings_zoom_minus", cx);
        assert_eq!(stored(&root, cx).ui_zoom, 1.1);
        click("settings_zoom_reset", cx);
        assert_eq!((stored(&root, cx).ui_zoom, text_of(&page, Stepper::Zoom, cx)), (1.0, "100%".to_string()));
        // `Reset` is there at 100 % too, and does nothing wrong there.
        click("settings_zoom_reset", cx);
        assert_eq!(stored(&root, cx).ui_zoom, 1.0);

        // The ends: 50 % and 200 %.
        store_and_sync(&root, &page, cx, |s| s.ui_zoom = 1.95);
        click("settings_zoom_plus", cx);
        assert_eq!(stored(&root, cx).ui_zoom, 2.0);
        click("settings_zoom_plus", cx);
        assert_eq!(stored(&root, cx).ui_zoom, 2.0);
        store_and_sync(&root, &page, cx, |s| s.ui_zoom = 0.5);
        click("settings_zoom_minus", cx);
        assert_eq!(stored(&root, cx).ui_zoom, 0.5);
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn a_click_on_plus_steps_the_line_height_and_the_row_shows_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        click("settings_line_height_plus", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_line_height, 1.3);
        assert!(file(&root, cx).contains("nexus_terminal_line_height: 1.3\n"), "{}", file(&root, cx));
        assert_eq!(text_of(&page, Stepper::LineHeight, cx), "130%");
        click("settings_line_height_minus", cx);
        click("settings_line_height_minus", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_line_height, 1.2);
        assert_eq!(text_of(&page, Stepper::LineHeight, cx), "120%");

        click("settings_cell_width_plus", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_cell_width, 1.05);
        assert_eq!(text_of(&page, Stepper::CellWidth, cx), "105%");
        click("settings_scroll_speed_minus", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_scroll_speed, 0.75);
        assert_eq!(text_of(&page, Stepper::ScrollSpeed, cx), "75%");
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn the_font_weight_steps_by_a_hundred_and_names_the_bold_weight(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert_eq!(
            page.read_with(cx, |p, _| Stepper::FontWeight.hint(&p.stored)).as_deref(),
            Some("Bold text is 700 (nexus_terminal_font_weight_bold in settings.yaml).")
        );
        for stepper in [Stepper::LineHeight, Stepper::CellWidth, Stepper::ScrollSpeed] {
            assert_eq!(page.read_with(cx, |p, _| stepper.hint(&p.stored)), None);
        }
        click("settings_font_weight_plus", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_font_weight, 500);
        assert!(file(&root, cx).contains("nexus_terminal_font_weight: 500\n"));
        assert_eq!(text_of(&page, Stepper::FontWeight, cx), "500");
        click("settings_font_weight_minus", cx);
        click("settings_font_weight_minus", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_font_weight, 300);
        // The bold weight is not the page's to change.
        assert_eq!(stored(&root, cx).nexus_terminal_font_weight_bold, 700);
        store_and_sync(&root, &page, cx, |s| s.nexus_terminal_font_weight_bold = 800);
        assert_eq!(
            page.read_with(cx, |p, _| Stepper::FontWeight.hint(&p.stored)).as_deref(),
            Some("Bold text is 800 (nexus_terminal_font_weight_bold in settings.yaml).")
        );
    }

    // Review Focus 2.
    #[gpui::test]
    fn quick_clicks_lose_no_step(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        // Five steps asked for before the first write has ended.
        page.update(cx, |p, cx| {
            for _ in 0..5 {
                p.step(Stepper::ScrollSpeed, true, cx);
            }
        });
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_terminal_scroll_speed, 2.25);
        assert_eq!(text_of(&page, Stepper::ScrollSpeed, cx), "225%");
        // By the button each write has ended before the next click.
        for _ in 0..5 {
            click("settings_scroll_speed_plus", cx);
        }
        assert_eq!(stored(&root, cx).nexus_terminal_scroll_speed, 3.5);

        store_and_sync(&root, &page, cx, |s| s.nexus_terminal_scroll_speed = 0.5);
        page.update(cx, |p, cx| {
            for _ in 0..5 {
                p.step(Stepper::ScrollSpeed, false, cx);
            }
        });
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_terminal_scroll_speed, 0.25);
        assert_eq!(text_of(&page, Stepper::ScrollSpeed, cx), "25%");

        // The same for the two rows with square buttons.
        page.update(cx, |p, cx| {
            for _ in 0..5 {
                p.step_font_size(true, cx);
                p.step_status_bar_font_size(true, cx);
            }
        });
        cx.run_until_parked();
        let s = stored(&root, cx);
        assert_eq!((s.nexus_terminal_font_size, s.status_bar_font_size), (19.0, 14.0));
    }

    // A value typed into the file between two steps is stepped from where
    // it is, as Dart does.
    #[gpui::test]
    fn a_value_between_two_steps_is_stepped_from_where_it_is(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        store_and_sync(&root, &page, cx, |s| {
            s.nexus_terminal_line_height = 1.23;
            s.nexus_terminal_font_weight = 450;
            s.status_bar_font_size = 11.7;
            s.nexus_terminal_font_size = 17.5;
        });
        assert_eq!(text_of(&page, Stepper::LineHeight, cx), "123%");
        assert_eq!(page.read_with(cx, |p, cx| p.font_size.read(cx).current_label()), label("17 pt"));
        assert_eq!(page.read_with(cx, |p, _| status_bar_font_size_text(&p.stored)), "11.7 pt");

        click("settings_line_height_plus", cx);
        click("settings_font_weight_plus", cx);
        click("settings_status_bar_font_size_inc", cx);
        click("settings_font_size_dec", cx);
        let s = stored(&root, cx);
        assert_eq!(
            (s.nexus_terminal_line_height, s.nexus_terminal_font_weight, s.status_bar_font_size, s.nexus_terminal_font_size),
            (1.28, 550, 12.2, 16.5)
        );
        assert_eq!(page.read_with(cx, |p, cx| p.font_size.read(cx).current_label()), label("16 pt"));

        // The last step before a bound lands on the bound.
        store_and_sync(&root, &page, cx, |s| s.nexus_terminal_line_height = 1.995);
        click("settings_line_height_plus", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_line_height, 2.0);
    }

    #[gpui::test]
    fn the_font_size_row_is_laid_out_as_dart_lays_it(cx: &mut TestAppContext) {
        let (_root, _page, cx) = shown(cx);
        let b = |selector: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector}"));
        let (list, dec, inc, sample) =
            (b("settings_font_size", cx), b("settings_font_size_dec", cx), b("settings_font_size_inc", cx), b("settings_font_size_sample", cx));
        assert_eq!(list.size.width, px(280.0));
        assert_eq!(dec.left() - list.right(), px(8.0));
        assert_eq!((dec.size.width, dec.size.height), (px(28.0), px(28.0)));
        assert_eq!(inc.left() - dec.right(), px(4.0));
        assert_eq!((inc.size.width, inc.size.height), (px(28.0), px(28.0)));
        assert_eq!(sample.left() - inc.right(), px(16.0));
        // The row is as high as the higher of the list and the sample, with
        // 12 px over it (the Terminal Font row) and under it (Zoom).
        let (row_top, row_bottom) = (list.top().min(sample.top()), list.bottom().max(sample.bottom()));
        assert_eq!(row_top - b("settings_terminal_font", cx).bottom(), px(12.0));
        let zoom = b("settings_zoom_minus", cx);
        assert_eq!(zoom.top() - row_bottom, px(12.0));
        let weight = b("settings_font_weight_minus", cx);
        assert_eq!(weight.top() - zoom.bottom(), px(8.0));
        // A stepper row is 32 px with 8 px under it.
        assert_eq!(b("settings_line_height_minus", cx).top() - weight.bottom(), px(8.0));
        // The hint starts 12 px after "+", and only Font Weight has one.
        assert_eq!(b("settings_font_weight_hint", cx).left() - b("settings_font_weight_plus", cx).right(), px(12.0));
        assert!(cx.debug_bounds("settings_line_height_hint").is_none());
    }

    #[gpui::test]
    fn a_bound_disables_its_button(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        store_and_sync(&root, &page, cx, |s| {
            s.nexus_terminal_line_height = 2.0;
            s.nexus_terminal_font_weight = 100;
        });
        let (line_height, font_weight) = page.read_with(cx, |p, _| {
            (
                (Stepper::LineHeight.can_down(&p.stored), Stepper::LineHeight.can_up(&p.stored)),
                (Stepper::FontWeight.can_down(&p.stored), Stepper::FontWeight.can_up(&p.stored)),
            )
        });
        assert_eq!((line_height, font_weight), ((true, false), (false, true)));

        // With a disk that refuses, a button that still works tells so; a
        // button at its bound does nothing at all.
        refuse_writes(&root, cx);
        click("settings_line_height_plus", cx);
        click("settings_font_weight_minus", cx);
        assert_eq!(toast(&root, cx), None);
        click("settings_line_height_minus", cx);
        let told = toast(&root, cx).expect("a toast");
        assert!(told.starts_with("Settings were not saved: settings file i/o failed"), "{told}");
        // What the store holds is what the row shows.
        assert_eq!(stored(&root, cx).nexus_terminal_line_height, 2.0);
        assert_eq!(text_of(&page, Stepper::LineHeight, cx), "200%");
    }

    #[gpui::test]
    fn the_font_size_buttons_step_one_point_within_8_and_36(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert_eq!(page.read_with(cx, |p, cx| p.font_size.read(cx).current_label()), label("14 pt"));
        click("settings_font_size_inc", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_font_size, 15.0);
        assert!(file(&root, cx).contains("nexus_terminal_font_size: 15.0\n"));
        assert_eq!(page.read_with(cx, |p, cx| p.font_size.read(cx).current_label()), label("15 pt"));
        assert_eq!(page.read_with(cx, |p, _| font_size_note(&p.stored)), "(15 pt)");
        click("settings_font_size_dec", cx);
        click("settings_font_size_dec", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_font_size, 13.0);

        // A pick in the list.
        page.update(cx, |p, cx| p.pick_font_size(28.0, cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_terminal_font_size, 28.0);
        assert_eq!(page.read_with(cx, |p, cx| p.font_size.read(cx).current_label()), label("28 pt"));
        // The sample is drawn between 10 and 18 pt, whatever the size.
        assert_eq!(page.read_with(cx, |p, _| preview_font_size(&p.stored)), 18.0);

        // The ends: the button at the end is dead.
        store_and_sync(&root, &page, cx, |s| s.nexus_terminal_font_size = 36.0);
        refuse_writes(&root, cx);
        click("settings_font_size_inc", cx);
        assert_eq!(toast(&root, cx), None);
        click("settings_font_size_dec", cx);
        assert!(toast(&root, cx).is_some());
        assert_eq!(stored(&root, cx).nexus_terminal_font_size, 36.0);
    }

    #[gpui::test]
    fn the_smallest_font_size_ends_the_steps_down(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        store_and_sync(&root, &page, cx, |s| s.nexus_terminal_font_size = 9.0);
        click("settings_font_size_dec", cx);
        click("settings_font_size_dec", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_font_size, 8.0);
        assert_eq!(page.read_with(cx, |p, cx| p.font_size.read(cx).current_label()), label("8 pt"));
        assert_eq!(page.read_with(cx, |p, _| preview_font_size(&p.stored)), 10.0);
        refuse_writes(&root, cx);
        click("settings_font_size_dec", cx);
        assert_eq!(toast(&root, cx), None);
    }

    // Review Focus 3.
    #[gpui::test]
    fn a_font_size_outside_the_list_is_shown_and_stepped_from(cx: &mut TestAppContext) {
        let (root, page, cx) = shown_with(cx, |paths| {
            std::fs::create_dir_all(paths.settings_file().parent().unwrap()).unwrap();
            std::fs::write(paths.settings_file(), "nexus_terminal_font_size: 17.0\n").unwrap();
        });
        let (shown_size, sizes) = page.read_with(cx, |p, cx| (p.font_size.read(cx).current_label(), p.font_size.read(cx).labels()));
        assert_eq!(shown_size, label("17 pt"));
        assert_eq!(sizes.len(), 15);
        assert_eq!(sizes[7..10], ["16 pt", "17 pt", "18 pt"]);

        click("settings_font_size_inc", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_font_size, 18.0);
        let (shown_size, sizes) = page.read_with(cx, |p, cx| (p.font_size.read(cx).current_label(), p.font_size.read(cx).labels()));
        assert_eq!(shown_size, label("18 pt"));
        assert_eq!(sizes.len(), 14);
        assert!(!sizes.contains(&"17 pt".to_string()));

        // The list of the box that is open is the one that is picked from.
        click("settings_font_size", cx);
        cx.simulate_input("22");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).nexus_terminal_font_size, 22.0);
    }

    #[gpui::test]
    fn the_status_bar_font_size_steps_by_half_a_point(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert_eq!(page.read_with(cx, |p, _| status_bar_font_size_text(&p.stored)), "11.5 pt");
        click("settings_status_bar_font_size_inc", cx);
        assert_eq!(stored(&root, cx).status_bar_font_size, 12.0);
        assert!(file(&root, cx).contains("status_bar_font_size: 12.0\n"));
        assert_eq!(page.read_with(cx, |p, _| status_bar_font_size_text(&p.stored)), "12.0 pt");
        click("settings_status_bar_font_size_dec", cx);
        click("settings_status_bar_font_size_dec", cx);
        assert_eq!(stored(&root, cx).status_bar_font_size, 11.0);

        // The buttons are 28 px squares around a 56 px value.
        let (dec, inc) =
            (cx.debug_bounds("settings_status_bar_font_size_dec").unwrap(), cx.debug_bounds("settings_status_bar_font_size_inc").unwrap());
        assert_eq!((dec.size.width, dec.size.height), (px(28.0), px(28.0)));
        assert_eq!(inc.left() - dec.right(), px(8.0 + 56.0 + 8.0));

        // 10 and 18 end the steps.
        store_and_sync(&root, &page, cx, |s| s.status_bar_font_size = 18.0);
        refuse_writes(&root, cx);
        click("settings_status_bar_font_size_inc", cx);
        assert_eq!(toast(&root, cx), None);
        click("settings_status_bar_font_size_dec", cx);
        assert!(toast(&root, cx).is_some());
        assert_eq!(stored(&root, cx).status_bar_font_size, 18.0);
        assert_eq!(page.read_with(cx, |p, _| status_bar_font_size_text(&p.stored)), "18.0 pt");
    }

    /// Clicks into the Interface Font field and types `text` over what it
    /// holds; an empty `text` empties it.
    fn type_font(text: &str, cx: &mut VisualTestContext) {
        // gpui tells of a loss of the focus only in an active window, and
        // a test window is none until it is asked to be.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        click("settings_interface_font", cx);
        cx.simulate_keystrokes("ctrl-a");
        if text.is_empty() {
            cx.simulate_keystrokes("backspace");
        } else {
            cx.simulate_input(text);
        }
        cx.run_until_parked();
    }

    /// A click on a part of the page that is no control.
    fn click_elsewhere(cx: &mut VisualTestContext) {
        click("settings_section:Session Tabs", cx);
    }

    fn font_field(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> String {
        page.read_with(cx, |p, cx| p.interface_font.input.read(cx).value().to_string())
    }

    fn font_field_focused(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> bool {
        let focus = page.read_with(cx, |p, cx| p.interface_font.input.read(cx).focus_handle(cx));
        cx.update(|window, _| focus.is_focused(window))
    }

    /// The setting the window last drew with, and the font it names.
    fn interface_font(cx: &mut VisualTestContext) -> (String, Option<String>) {
        cx.update(|_, cx| (InterfaceFont::setting(cx), InterfaceFont::family(cx).map(|f| f.to_string())))
    }

    #[gpui::test]
    fn enter_saves_the_typed_font_and_the_window_uses_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert_eq!(font_field(&page, cx), "Courier");
        assert_eq!(interface_font(cx), ("Courier".to_string(), None));
        // The field is 280 x 42 px after the 140 px label, 8 px under
        // Scroll Speed and 8 px over Status Bar Font Size.
        let (field, page_bounds) = (cx.debug_bounds("settings_interface_font").unwrap(), cx.debug_bounds("settings_page").unwrap());
        assert_eq!((field.size.width, field.size.height), (px(280.0), px(42.0)));
        assert_eq!(field.left() - page_bounds.left(), px(24.0 + 140.0));
        assert_eq!(field.top() - cx.debug_bounds("settings_scroll_speed_plus").unwrap().bottom(), px(8.0));
        assert_eq!(cx.debug_bounds("settings_status_bar_font_size_row").unwrap().top() - field.bottom(), px(8.0));

        // A font of this PC (the test platform may list none).
        let installed = cx.update(|window, _| window.text_system().all_font_names());
        let plain = |n: &&String| n.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ') && !n.eq_ignore_ascii_case("Courier");
        let name = installed.iter().find(plain).cloned();
        let typed = name.clone().unwrap_or_else(|| "Segoe UI".to_string());
        type_font(&typed, cx);
        assert!(font_field_focused(&page, cx));
        assert_eq!(stored(&root, cx).interface_font, "Courier", "typing alone saves nothing");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).interface_font, typed);
        assert!(file(&root, cx).contains(&format!("interface_font: \"{typed}\"\n")), "{}", file(&root, cx));
        // Enter ends the typing, as in Flutter: the field gives the focus up.
        assert!(!font_field_focused(&page, cx));
        assert_eq!(font_field(&page, cx), typed);
        // The window read the name when it drew, and uses the font when
        // this PC has it.
        assert_eq!(interface_font(cx), (typed, name));
        assert_eq!(toast(&root, cx), None);
        // The shortcuts of the window work from where the focus went.
        cx.simulate_keystrokes("ctrl-shift-p");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
    }

    #[gpui::test]
    fn leaving_the_field_saves_too(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        type_font("Consolas", cx);
        assert!(font_field_focused(&page, cx));
        click_elsewhere(cx);
        assert!(!font_field_focused(&page, cx));
        assert_eq!(stored(&root, cx).interface_font, "Consolas");
        assert_eq!(font_field(&page, cx), "Consolas");

        // A click on another control leaves the field as well.
        type_font("Tahoma", cx);
        click("settings_line_height_plus", cx);
        assert_eq!(stored(&root, cx).interface_font, "Tahoma");
        assert_eq!(stored(&root, cx).nexus_terminal_line_height, 1.3);
    }

    #[gpui::test]
    fn an_empty_name_goes_back_to_courier(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        type_font("Consolas", cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).interface_font, "Consolas");

        type_font("", cx);
        assert_eq!(font_field(&page, cx), "");
        click_elsewhere(cx);
        assert_eq!(stored(&root, cx).interface_font, "Courier");
        assert!(file(&root, cx).contains("interface_font: \"Courier\"\n"));
        // Without the focus the field shows the stored name.
        assert_eq!(font_field(&page, cx), "Courier");
        assert_eq!(interface_font(cx), ("Courier".to_string(), None));
    }

    #[gpui::test]
    fn quotes_and_backslashes_are_dropped(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        type_font("  \"Fira\\Code\" ", cx);
        assert_eq!(font_field(&page, cx), "  \"Fira\\Code\" ");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).interface_font, "FiraCode");
        assert!(file(&root, cx).contains("interface_font: \"FiraCode\"\n"));
        // The field shows what was stored, not what was typed.
        assert_eq!(font_field(&page, cx), "FiraCode");

        // The stored name typed again in another shape is no save, and the
        // field goes back to the stored spelling.
        let saves = page.read_with(cx, |p, _| p.interface_font.saves);
        type_font(" \"FiraCode\" ", cx);
        click_elsewhere(cx);
        assert_eq!(font_field(&page, cx), "FiraCode");
        assert_eq!(page.read_with(cx, |p, _| p.interface_font.saves), saves);
    }

    #[gpui::test]
    fn a_field_without_the_focus_shows_the_stored_name(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        store_and_sync(&root, &page, cx, |s| s.interface_font = "Tahoma".into());
        assert_eq!(font_field(&page, cx), "Tahoma");

        // While it is typed in, it is left alone.
        type_font("Ari", cx);
        store_and_sync(&root, &page, cx, |s| s.interface_font = "Verdana".into());
        assert_eq!(font_field(&page, cx), "Ari");
        // Leaving it saves what it holds, as Dart does.
        click_elsewhere(cx);
        assert_eq!(stored(&root, cx).interface_font, "Ari");
        assert_eq!(font_field(&page, cx), "Ari");
    }

    #[gpui::test]
    fn a_font_the_disk_refuses_is_told_once_and_the_field_goes_back(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        refuse_writes(&root, cx);
        type_font("Consolas", cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let told = toast(&root, cx).expect("a toast");
        assert!(told.starts_with("Settings were not saved: settings file i/o failed"), "{told}");
        assert_eq!(stored(&root, cx).interface_font, "Courier");
        assert_eq!(font_field(&page, cx), "Courier");
        assert_eq!(interface_font(cx), ("Courier".to_string(), None));
        // Enter and the loss of the focus it brings are one save, not two.
        assert_eq!(page.read_with(cx, |p, _| p.interface_font.saves), 1);
    }

    // Enter three times faster than the disk: every name is written, in
    // the order typed, and the last one typed is the one kept.
    #[gpui::test]
    fn a_name_typed_while_others_are_written_is_the_one_kept(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update_in(cx, |p, window, cx| {
            for name in ["Tahoma", "Verdana", "Tahoma"] {
                p.interface_font.input.update(cx, |field, cx| field.set_value(name, window, cx));
                p.commit(TextSetting::InterfaceFont, cx);
                // The same name again while it is under way is no save.
                p.commit(TextSetting::InterfaceFont, cx);
            }
        });
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).interface_font, "Tahoma");
        assert_eq!(page.read_with(cx, |p, _| (p.interface_font.saves, p.interface_font.in_flight.clone())), (3, None));
        // With nothing under way, the stored name is no save.
        page.update(cx, |p, cx| p.commit(TextSetting::InterfaceFont, cx));
        cx.run_until_parked();
        assert_eq!(page.read_with(cx, |p, _| p.interface_font.saves), 3);
    }

    #[gpui::test]
    fn opening_the_palette_saves_the_field(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        type_font("Tahoma", cx);
        cx.simulate_keystrokes("ctrl-shift-p");
        cx.run_until_parked();
        assert_eq!(modal_count(&root, cx), 1);
        assert_eq!(stored(&root, cx).interface_font, "Tahoma");
        assert!(!font_field_focused(&page, cx));
    }

    #[gpui::test]
    fn hiding_the_page_saves_the_field_and_gives_the_focus_up(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        type_font("  Tahoma ", cx);
        assert!(font_field_focused(&page, cx));
        // Settings off: back to the page before it.
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).interface_font, "Tahoma");
        // The focus is not left on a field that is not drawn.
        assert!(!font_field_focused(&page, cx));
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        assert!(!font_field_focused(&page, cx));
        assert_eq!(font_field(&page, cx), "Tahoma");
        // The same from the page's own focus (after Enter).
        type_font("Verdana", cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(cx.update(|window, cx| page.read(cx).holds_focus(window, cx)));
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        assert!(!cx.update(|window, cx| page.read(cx).holds_focus(window, cx)));
    }

    #[test]
    fn a_text_is_new_against_what_the_file_will_hold() {
        // Nothing under way: the stored text is not new.
        assert!(!text_is_new("Tahoma", None, "Tahoma"));
        assert!(text_is_new("Verdana", None, "Tahoma"));
        // Enter and the loss of the focus it brings: one save.
        assert!(!text_is_new("Verdana", Some("Verdana"), "Tahoma"));
        // The stored text typed again while another is under way is new:
        // the other would be the last one written.
        assert!(text_is_new("Tahoma", Some("Verdana"), "Tahoma"));
    }

    /// Clicks into the Local shell field and types `text` over what it
    /// holds; an empty `text` empties it.
    fn type_shell(text: &str, cx: &mut VisualTestContext) {
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        click("settings_local_shell_field", cx);
        cx.simulate_keystrokes("ctrl-a");
        if text.is_empty() {
            cx.simulate_keystrokes("backspace");
        } else {
            cx.simulate_input(text);
        }
        cx.run_until_parked();
    }

    fn shell_field(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> String {
        page.read_with(cx, |p, cx| p.local_shell.input.read(cx).value().to_string())
    }

    fn shell_note(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> (String, bool) {
        page.read_with(cx, |p, _| (p.shell_note.text.clone(), p.shell_note.missing))
    }

    /// A file that is there, under the test's home.
    fn a_program(root: &Entity<Root>, name: &str, cx: &mut VisualTestContext) -> std::path::PathBuf {
        let path = settings_file(root, cx).parent().unwrap().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"").unwrap();
        path
    }

    #[gpui::test]
    fn the_local_terminal_section_is_laid_out_as_dart_lays_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let b = |selector: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector}"));
        // After Runbooks and before Logs, 24 px apart.
        let title = b("settings_section:Local Terminal", cx);
        assert_eq!(title.top() - b("settings_notebook_preview", cx).bottom(), px(24.0));
        let (field, browse, page_bounds) = (b("settings_local_shell_field", cx), b("settings_local_shell_browse", cx), b("settings_page", cx));
        // The field fills the row up to the button: 30 px high, 8 px, then
        // `Browse…` (32 px high) at the page's right padding.
        assert_eq!(field.left() - page_bounds.left(), px(24.0));
        assert_eq!(field.size.height, px(30.0));
        assert_eq!(browse.left() - field.right(), px(8.0));
        assert_eq!(browse.size.height, px(32.0));
        assert_eq!(page_bounds.right() - browse.right(), px(24.0));
        // The row is 32 px high: 8 px of the section's padding and the
        // 12 px label with 6 px under it lie between the title and it.
        assert!(browse.top() - title.bottom() > px(8.0 + 12.0 + 6.0));
        // `Use Default` is there only for a shell that is set.
        assert!(cx.debug_bounds("settings_local_shell_reset").is_none());
        let shell = a_program(&root, "shell.exe", cx);
        store_and_sync(&root, &page, cx, |s| s.local_shell = shell.display().to_string());
        let (field, browse, reset) = (b("settings_local_shell_field", cx), b("settings_local_shell_browse", cx), b("settings_local_shell_reset", cx));
        assert_eq!(browse.left() - field.right(), px(8.0));
        assert_eq!(reset.left() - browse.right(), px(8.0));
        assert_eq!(reset.size.height, px(32.0));
        assert_eq!(page_bounds.right() - reset.right(), px(24.0));
        // The next section is 24 px under this one's 8 px of padding.
        let note_bottom = b("settings_local_shell_hint", cx).bottom();
        assert_eq!(b("settings_section:Logs", cx).top() - note_bottom, px(8.0 + 24.0));
    }

    #[gpui::test]
    fn typing_a_shell_and_enter_saves_it_trimmed(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert_eq!(shell_field(&page, cx), "");
        type_shell("  wsl.exe  ", cx);
        assert_eq!(stored(&root, cx).local_shell, "", "typing alone saves nothing");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).local_shell, "wsl.exe");
        assert!(file(&root, cx).contains("local_shell: 'wsl.exe'\n"), "{}", file(&root, cx));
        // Enter gives the focus up, and the field shows the stored text.
        assert_eq!(shell_field(&page, cx), "wsl.exe");
        assert_eq!(page.read_with(cx, |p, _| p.local_shell.saves), 1);
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn leaving_the_shell_field_saves_too(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        type_shell("cmd.exe", cx);
        click_elsewhere(cx);
        assert_eq!(stored(&root, cx).local_shell, "cmd.exe");
        assert_eq!(shell_field(&page, cx), "cmd.exe");
        // An emptied field is the default again.
        type_shell("", cx);
        click_elsewhere(cx);
        assert_eq!(stored(&root, cx).local_shell, "");
        assert!(cx.debug_bounds("settings_local_shell_reset").is_none());
    }

    #[gpui::test]
    fn browse_fills_the_field_and_saves(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let shell = a_program(&root, "my shell.exe", cx);
        click("settings_local_shell_browse", cx);
        assert!(cx.did_prompt_for_paths());
        let picked = shell.clone();
        cx.simulate_path_prompt_response(move |options| {
            // One file, not a folder, under the button `Use This Shell`.
            assert!(options.files && !options.directories && !options.multiple);
            assert_eq!(options.prompt.as_ref().map(|p| p.to_string()), label("Use This Shell"));
            Some(vec![picked])
        });
        cx.run_until_parked();
        let text = shell.display().to_string();
        assert_eq!(stored(&root, cx).local_shell, text);
        assert_eq!(shell_field(&page, cx), text);
        assert_eq!(shell_note(&page, cx), (format!("New local tabs start {text}"), false));
        assert!(cx.debug_bounds("settings_local_shell_reset").is_some());
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn a_cancelled_browse_changes_nothing(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        store_and_sync(&root, &page, cx, |s| s.local_shell = "wsl.exe".into());
        let before = file(&root, cx);
        click("settings_local_shell_browse", cx);
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        assert_eq!(file(&root, cx), before);
        assert_eq!(shell_field(&page, cx), "wsl.exe");
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn use_default_shows_only_for_a_set_shell_and_clears_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert!(cx.debug_bounds("settings_local_shell_reset").is_none());
        store_and_sync(&root, &page, cx, |s| s.local_shell = "wsl.exe".into());
        assert_eq!(shell_field(&page, cx), "wsl.exe");
        click("settings_local_shell_reset", cx);
        assert_eq!(stored(&root, cx).local_shell, "");
        assert!(file(&root, cx).contains("local_shell: ''\n"), "{}", file(&root, cx));
        assert_eq!(shell_field(&page, cx), "");
        assert!(cx.debug_bounds("settings_local_shell_reset").is_none());

        // Text typed and not yet saved goes too: the click leaves the
        // field first, and the default is what is stored last.
        type_shell("cmd.exe", cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        type_shell("powershell.exe", cx);
        click("settings_local_shell_reset", cx);
        assert_eq!(stored(&root, cx).local_shell, "");
        assert_eq!(shell_field(&page, cx), "");
    }

    #[gpui::test]
    fn the_note_follows_the_setting(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let default = nexus_core::connection::local::default_local_shell();
        assert_eq!(shell_note(&page, cx), (format!("Using {default}  (default)"), false));
        // A bare name is found through PATH and never looked for.
        store_and_sync(&root, &page, cx, |s| s.local_shell = "wsl.exe".into());
        assert_eq!(shell_note(&page, cx), ("New local tabs start wsl.exe".to_string(), false));
        // A path with nothing there.
        let gone = settings_file(&root, cx).parent().unwrap().join("gone.exe").display().to_string();
        let setting = gone.clone();
        store_and_sync(&root, &page, cx, move |s| s.local_shell = setting.clone());
        assert_eq!(shell_note(&page, cx), (format!("Not found: {gone}. New local tabs fall back to the default."), true));
        // A folder is not a shell (Dart asks `File.existsSync`).
        let folder = settings_file(&root, cx).parent().unwrap().display().to_string();
        let setting = folder.clone();
        store_and_sync(&root, &page, cx, move |s| s.local_shell = setting.clone());
        assert_eq!(shell_note(&page, cx), (format!("Not found: {folder}. New local tabs fall back to the default."), true));
        // A file that is there.
        let shell = a_program(&root, "shell.exe", cx).display().to_string();
        let setting = shell.clone();
        store_and_sync(&root, &page, cx, move |s| s.local_shell = setting.clone());
        assert_eq!(shell_note(&page, cx), (format!("New local tabs start {shell}"), false));
    }

    #[gpui::test]
    fn a_shell_the_disk_refuses_is_told_and_the_field_goes_back(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        refuse_writes(&root, cx);
        type_shell("wsl.exe", cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let told = toast(&root, cx).expect("a toast");
        assert!(told.starts_with("Settings were not saved: settings file i/o failed"), "{told}");
        assert_eq!(stored(&root, cx).local_shell, "");
        assert_eq!(shell_field(&page, cx), "");
        assert_eq!(page.read_with(cx, |p, _| p.local_shell.saves), 1);
    }

    // The test executor runs what waits in the background in an order of
    // its own, another one each time.
    #[gpui::test(iterations = 30)]
    fn writes_land_in_the_order_they_were_asked_for(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| {
            p.save(|s| s.local_shell = "first.exe".into(), cx);
            p.save(|s| s.local_shell = "second.exe".into(), cx);
            p.save(|s| s.local_shell = "last.exe".into(), cx);
        });
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).local_shell, "last.exe");
        assert!(file(&root, cx).contains("local_shell: 'last.exe'\n"), "{}", file(&root, cx));
    }

    #[gpui::test]
    fn the_buttons_keep_material_s_padding(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        store_and_sync(&root, &page, cx, |s| s.local_shell = "wsl.exe".into());
        let insets = |button: &'static str, content: &'static str, cx: &mut VisualTestContext| {
            let (b, c) = (cx.debug_bounds(button).unwrap(), cx.debug_bounds(content).unwrap());
            (c.left() - b.left(), b.right() - c.right(), b.size.height)
        };
        // `OutlinedButton.icon`: 16 px before the icon and 24 px after the
        // label, from the edge of the box; the outline is inside it.
        assert_eq!(
            insets("settings_local_shell_browse", "settings_local_shell_browse_content", cx),
            (px(16.0), px(24.0), px(32.0))
        );
        // `TextButton`: 12 px each side.
        assert_eq!(
            insets("settings_local_shell_reset", "settings_local_shell_reset_content", cx),
            (px(12.0), px(12.0), px(32.0))
        );
    }

    #[gpui::test]
    fn browse_after_typing_keeps_the_file_picked(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let shell = a_program(&root, "picked.exe", cx);
        type_shell("typed.exe", cx);
        // The click takes the focus from the field: the typed text is
        // saved, and the file after it.
        click("settings_local_shell_browse", cx);
        let picked = shell.clone();
        cx.simulate_path_prompt_response(move |_| Some(vec![picked]));
        cx.run_until_parked();
        let text = shell.display().to_string();
        assert_eq!(stored(&root, cx).local_shell, text);
        assert_eq!(shell_field(&page, cx), text);
        assert_eq!(page.read_with(cx, |p, _| p.local_shell.saves), 1, "the typed text was one save");
    }

    #[gpui::test]
    fn a_picker_that_fails_is_told_and_changes_nothing(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let before = file(&root, cx);
        let picked = page.update(cx, |p, cx| {
            (
                // Cancelled; nothing picked; the picker went away.
                p.picked(Ok::<_, ()>(Ok::<_, String>(None)), cx),
                p.picked(Ok::<_, ()>(Ok::<_, String>(Some(Vec::new()))), cx),
                p.picked(Err::<Result<_, String>, _>(()), cx),
            )
        });
        cx.run_until_parked();
        assert_eq!((picked, toast(&root, cx)), ((None, None, None), None));

        let failed = page.update(cx, |p, cx| p.picked(Ok::<_, ()>(Err("no such interface".to_string())), cx));
        cx.run_until_parked();
        assert_eq!(failed, None);
        assert_eq!(toast(&root, cx), label("The picker could not be opened: no such interface"));
        assert_eq!(file(&root, cx), before);

        let one = std::path::PathBuf::from(r"C:\Windows\System32\cmd.exe");
        let got = page.update(cx, |p, cx| p.picked(Ok::<_, ()>(Ok::<_, String>(Some(vec![one.clone(), "D:\\other".into()]))), cx));
        assert_eq!(got, Some(one));
    }

    #[gpui::test]
    fn the_note_looks_at_the_disk_again_when_the_page_comes_up(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let shell = settings_file(&root, cx).parent().unwrap().join("later.exe");
        let text = shell.display().to_string();
        let setting = text.clone();
        store_and_sync(&root, &page, cx, move |s| s.local_shell = setting.clone());
        let missing = (format!("Not found: {text}. New local tabs fall back to the default."), true);
        assert_eq!(shell_note(&page, cx), missing);

        a_program(&root, "later.exe", cx);
        // Another setting written: the disk is not asked again.
        click("settings_font_weight_plus", cx);
        assert_eq!(stored(&root, cx).nexus_terminal_font_weight, 500);
        assert_eq!(shell_note(&page, cx), missing);
        // The page hidden and shown.
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        assert_eq!(shell_note(&page, cx), (format!("New local tabs start {text}"), false));
    }

    #[gpui::test]
    fn a_press_dragged_away_is_no_tap(cx: &mut TestAppContext) {
        use gpui::{MouseButton, point};
        let (root, _page, cx) = shown(cx);
        // Tall enough for the button to be on the screen.
        cx.simulate_resize(gpui::size(px(1000.0), px(2400.0)));
        cx.run_until_parked();
        let browse = cx.debug_bounds("settings_local_shell_browse").unwrap();
        let down = browse.center();
        // Let go 19 px from the press, still on the button: Flutter's tap
        // is given up past 18 px.
        cx.simulate_mouse_down(down, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(point(down.x + px(19.0), down.y), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(!cx.did_prompt_for_paths());
        // Let go off the button, close to the press: a tap.
        let edge = point(browse.left() + px(2.0), down.y);
        cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(point(edge.x - px(6.0), edge.y), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        // A press that began off the button and ends on it is none.
        cx.simulate_mouse_down(point(edge.x - px(6.0), edge.y), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(edge, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(!cx.did_prompt_for_paths());
        assert_eq!(toast(&root, cx), None);
    }

    // `TapGestureRecognizer` gives the tap up at the move that goes past
    // the slop, not at the release.
    #[gpui::test]
    fn a_press_that_strays_is_no_tap_though_it_comes_back(cx: &mut TestAppContext) {
        use gpui::{MouseButton, point};
        let (root, _page, cx) = shown(cx);
        // Tall enough for the button to be on the screen.
        cx.simulate_resize(gpui::size(px(1000.0), px(2400.0)));
        cx.run_until_parked();
        let down = cx.debug_bounds("settings_local_shell_browse").unwrap().center();
        cx.simulate_mouse_down(down, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(point(down.x, down.y + px(19.0)), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(down, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(down, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(!cx.did_prompt_for_paths());
        // A move within the slop keeps the tap.
        cx.simulate_mouse_down(down, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(point(down.x, down.y + px(10.0)), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(down, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        assert_eq!(toast(&root, cx), None);
    }

    // A press whose release never came (the window lost the mouse) is
    // forgotten when the mouse next goes down, on the page or off it.
    #[gpui::test]
    fn a_press_left_over_is_forgotten_at_the_next_press(cx: &mut TestAppContext) {
        use gpui::{MouseButton, point};
        let (root, _page, cx) = shown(cx);
        let page_box = cx.debug_bounds("settings_page").unwrap();
        let down = cx.debug_bounds("settings_local_shell_browse").unwrap().center();
        assert!(page_box.left() >= px(2.0), "the page has a frame at its left: {page_box:?}");
        // In the page's own margin, and off the page: on its frame.
        for elsewhere in [point(page_box.left() + px(4.0), down.y), point(px(1.0), down.y)] {
            cx.simulate_mouse_down(down, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_down(elsewhere, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(down, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
            assert!(!cx.did_prompt_for_paths(), "{elsewhere:?}");
        }
        assert_eq!(toast(&root, cx), None);
    }

    // A write ahead in the queue ends and the controls are made to show
    // the file: a field whose own text is still to be written keeps it.
    #[gpui::test]
    fn a_field_keeps_its_text_while_its_own_write_waits(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update_in(cx, |p, window, cx| {
            p.save(|s| s.logs_folder = r"D:\Logs".into(), cx);
            p.local_shell.input.update(cx, |field, cx| field.set_value("typed.exe", window, cx));
            p.commit(TextSetting::LocalShell, cx);
            // What the end of the first write does.
            p.sync_from_store(cx);
            p.sync_fields(window, cx);
        });
        assert_eq!(shell_field(&page, cx), "typed.exe");
        cx.run_until_parked();
        assert_eq!((stored(&root, cx).local_shell.as_str(), shell_field(&page, cx).as_str()), ("typed.exe", "typed.exe"));
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn a_refused_write_does_not_stop_the_queue(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let (root, page, cx) = shown(cx);
        let path = settings_file(&root, cx);
        let ended = Rc::new(RefCell::new(Vec::new()));
        let (first, second, third) = (ended.clone(), ended.clone(), ended.clone());
        let (refuse, allow) = (path.clone(), path.clone());
        page.update(cx, |p, cx| {
            p.save_then(
                |s| s.local_shell = "first.exe".into(),
                move |_, saved, _| {
                    first.borrow_mut().push(saved);
                    // From here the disk refuses the file…
                    let _ = std::fs::remove_file(&refuse);
                    std::fs::create_dir_all(&refuse).unwrap();
                },
                cx,
            );
            p.save_then(
                |s| s.logs_folder = r"D:\Refused".into(),
                move |_, saved, _| {
                    second.borrow_mut().push(saved);
                    // …and from here it takes it again.
                    std::fs::remove_dir(&allow).unwrap();
                },
                cx,
            );
            p.save_then(|s| s.local_shell = "last.exe".into(), move |_, saved, _| third.borrow_mut().push(saved), cx);
        });
        cx.run_until_parked();
        // Each write ended once, in its turn, and the one refused took
        // nothing with it.
        assert_eq!(*ended.borrow(), [true, false, true]);
        let s = stored(&root, cx);
        assert_eq!((s.local_shell.as_str(), s.logs_folder.as_str()), ("last.exe", ""));
        assert!(file(&root, cx).contains("local_shell: 'last.exe'\n") && !file(&root, cx).contains("Refused"), "{}", file(&root, cx));
        assert!(toast(&root, cx).is_some_and(|t| t.starts_with("Settings were not saved: ")), "{:?}", toast(&root, cx));
        page.read_with(cx, |p, _| assert!(!p.writing && p.writes.is_empty()));
    }

    // Each folder is opened once its own write has ended; the storage
    // opened last is of the folder the file names.
    #[gpui::test(iterations = 30)]
    fn two_folder_changes_in_a_row_end_on_the_last(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let (default, _) = storage(&root, cx);
        let first = a_sessions_folder(&root, "first", "sess_first", cx);
        let last = a_sessions_folder(&root, "last", "sess_last", cx);
        page.update(cx, |p, cx| {
            p.set_folder(FolderSetting::Sessions, first.display().to_string(), cx);
            p.set_folder(FolderSetting::Sessions, last.display().to_string(), cx);
        });
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).sessions_folder, last.display().to_string());
        assert_eq!(storage(&root, cx), (last.clone(), None));
        let ids = session_ids(&root, cx);
        assert!(ids.contains(&"sess_last".to_string()) && !ids.contains(&"sess_first".to_string()), "{ids:?}");

        // `Use Default` right after a choice.
        page.update(cx, |p, cx| {
            p.set_folder(FolderSetting::Sessions, first.display().to_string(), cx);
            p.set_folder(FolderSetting::Sessions, String::new(), cx);
        });
        cx.run_until_parked();
        assert_eq!((stored(&root, cx).sessions_folder.as_str(), storage(&root, cx)), ("", (default, None)));
        assert_eq!(page.read_with(cx, |p, _| p.reopenings), 4);
        assert_eq!(toast(&root, cx), None);
    }

    /// A folder under the test's Documents.
    fn a_folder(root: &Entity<Root>, name: &str, cx: &mut VisualTestContext) -> PathBuf {
        let folder = root.read_with(cx, |r, _| r.workspace().paths().documents().join(name));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Such a folder with the session `id` in it, written as the app
    /// writes it.
    fn a_sessions_folder(root: &Entity<Root>, name: &str, id: &str, cx: &mut VisualTestContext) -> PathBuf {
        use nexus_core::sessions::manager::SessionManager;
        use nexus_core::sessions::model::SessionProfile;
        let folder = a_folder(root, name, cx);
        let mut m = SessionManager::open_storage(folder.clone(), folder.join("no-legacy.json"));
        m.create_session(SessionProfile::new(id.into(), id.into(), chrono::Local::now().naive_local())).unwrap();
        folder
    }

    fn session_ids(root: &Entity<Root>, cx: &mut VisualTestContext) -> Vec<String> {
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let m = sessions.lock().unwrap();
        let mut ids: Vec<String> = m.sessions().iter().map(|s| s.id.clone()).collect();
        ids.sort();
        ids
    }

    /// Where the sessions are kept, and why they could not be read.
    fn storage(root: &Entity<Root>, cx: &mut VisualTestContext) -> (PathBuf, Option<String>) {
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let m = sessions.lock().unwrap();
        (m.storage_folder().to_path_buf(), m.load_error().map(str::to_owned))
    }

    /// Every file under `dir` with its bytes.
    fn tree(dir: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
        let (mut out, mut todo) = (Vec::new(), vec![dir.to_path_buf()]);
        while let Some(dir) = todo.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for path in entries.flatten().map(|e| e.path()) {
                if path.is_dir() {
                    todo.push(path);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    out.push((path, bytes));
                }
            }
        }
        out.sort();
        out
    }

    /// Presses a `Choose Folder…` and answers its picker.
    fn pick_folder(choose: &'static str, folder: Option<&std::path::Path>, cx: &mut VisualTestContext) {
        click(choose, cx);
        assert!(cx.did_prompt_for_paths(), "{choose} opens the picker");
        let folder = folder.map(|f| f.to_path_buf());
        cx.simulate_path_prompt_response(move |options| {
            // One folder, under the button `Use This Folder`.
            assert!(options.directories && !options.files && !options.multiple);
            assert_eq!(options.prompt.as_ref().map(|p| p.to_string()), label("Use This Folder"));
            folder.map(|f| vec![f])
        });
        cx.run_until_parked();
    }

    fn folder_in_use(page: &Entity<SettingsPage>, setting: FolderSetting, cx: &mut VisualTestContext) -> (String, bool) {
        page.read_with(cx, |p, _| p.folder_in_use(setting))
    }

    fn banners(root: &Entity<Root>, cx: &mut VisualTestContext) -> Vec<String> {
        root.read_with(cx, |r, _| r.banner_texts())
    }

    /// The title and the folder of each row.
    const FOLDER_LINES: [(&str, &str); 2] = [
        ("settings_logs_folder_title", "settings_logs_folder_subtitle"),
        ("settings_sessions_folder_title", "settings_sessions_folder_subtitle"),
    ];

    const FOLDER_ROWS: [(&str, &str, &str, &str); 2] = [
        ("settings_logs_folder", "settings_logs_folder_text", "settings_logs_folder_choose", "settings_logs_folder_reset"),
        (
            "settings_sessions_folder",
            "settings_sessions_folder_text",
            "settings_sessions_folder_choose",
            "settings_sessions_folder_reset",
        ),
    ];

    #[gpui::test]
    fn the_logs_section_is_laid_out_as_dart_lays_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let bounds = |selector: &'static str, cx: &mut VisualTestContext| {
            cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn"))
        };
        let page_box = bounds("settings_page", cx);
        let title = bounds("settings_section:Logs", cx);
        let sentence = bounds("settings_logs_note", cx);
        // Between Local Terminal and Startup & Sessions, 24 px from each.
        assert_eq!(title.top() - bounds("settings_local_shell_hint", cx).bottom(), px(8.0 + 24.0));
        assert_eq!(bounds("settings_section:Startup & Sessions", cx).top() - sentence.bottom(), px(24.0));

        // Two tiles of two lines under the title, then the sentence.
        let mut top = title.bottom();
        for ((row, text, choose, reset), (first, second)) in FOLDER_ROWS.into_iter().zip(FOLDER_LINES) {
            let (row, text, choose) = (bounds(row, cx), bounds(text, cx), bounds(choose, cx));
            let (first, second) = (bounds(first, cx), bounds(second, cx));
            assert_eq!((row.top(), row.size.height), (top, px(64.0)));
            assert_eq!((row.left() - page_box.left(), row.size.width), (px(24.0), page_box.size.width - px(48.0)));
            // `Choose Folder…` ends the row, in its middle; the gap of a
            // `ListTile` and the 8 px of the row before it.
            assert_eq!((choose.right(), choose.size.height, choose.top() - row.top()), (row.right(), px(32.0), px(16.0)));
            assert_eq!((text.left(), choose.left() - text.right()), (row.left(), px(12.0 + 8.0)));
            // The two lines are where a `ListTile` puts them: by their
            // baselines, for the font the page is drawn in. The font of
            // the tests has an ascent of 1.025 and a descent of -0.275 of
            // its size.
            let lines = tile_lines(TileFont { ratio: 1.025 / 1.3, title: (12.3, -3.3), folder: (11.275, -3.025) });
            let (over_first, over_second) = (first.top() - row.top(), second.top() - row.top());
            assert!(
                (over_first - px(lines.title)).abs() <= px(0.5) && (over_second - px(lines.folder)).abs() <= px(0.5),
                "{over_first:?} and {over_second:?} for {lines:?}"
            );
            // Both across the text's column; the folder is cut there.
            assert_eq!((first.left(), second.left(), second.right()), (text.left(), text.left(), text.right()));
            assert!(cx.debug_bounds(reset).is_none(), "{reset}: the default folder has no Use Default");
            top = row.bottom();
        }
        assert_eq!(sentence.top(), top);

        // The folders in use are the app's own.
        let paths = root.read_with(cx, |r, _| r.workspace().paths().clone());
        assert_eq!(folder_in_use(&page, FolderSetting::Logs, cx), (paths.default_logs_dir().display().to_string(), true));
        assert_eq!(
            folder_in_use(&page, FolderSetting::Sessions, cx),
            (paths.default_sessions_dir().display().to_string(), true)
        );

        // A folder of the user's: `Use Default`, 8 px, `Choose Folder…`.
        store_and_sync(&root, &page, cx, |s| {
            s.logs_folder = r"D:\Logs".into();
            s.sessions_folder = r"D:\Team".into();
        });
        for (_, text, choose, reset) in FOLDER_ROWS {
            let (text, choose, reset) = (bounds(text, cx), bounds(choose, cx), bounds(reset, cx));
            assert_eq!((reset.left() - text.right(), choose.left() - reset.right()), (px(12.0), px(8.0)));
            assert_eq!((reset.top(), reset.size.height), (choose.top(), px(32.0)));
        }
        assert_eq!(folder_in_use(&page, FolderSetting::Logs, cx), (r"D:\Logs".to_string(), false));
        assert_eq!(folder_in_use(&page, FolderSetting::Sessions, cx), (r"D:\Team".to_string(), false));
    }

    #[gpui::test]
    fn choosing_a_logs_folder_saves_it_and_use_default_clears_it(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let default = folder_in_use(&page, FolderSetting::Logs, cx);
        let folder = a_folder(&root, "my logs", cx);
        pick_folder("settings_logs_folder_choose", Some(&folder), cx);
        let text = folder.display().to_string();
        assert_eq!(stored(&root, cx).logs_folder, text);
        assert_eq!(folder_in_use(&page, FolderSetting::Logs, cx), (text, false));
        assert!(file(&root, cx).contains("logs_folder: '"), "{}", file(&root, cx));

        click("settings_logs_folder_reset", cx);
        assert_eq!(stored(&root, cx).logs_folder, "");
        assert!(file(&root, cx).contains("logs_folder: ''\n"), "{}", file(&root, cx));
        assert_eq!(folder_in_use(&page, FolderSetting::Logs, cx), default);
        assert!(cx.debug_bounds("settings_logs_folder_reset").is_none());
        // The sessions are no business of the logs folder.
        assert_eq!(page.read_with(cx, |p, _| p.reopenings), 0);
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn choosing_a_sessions_folder_reopens_the_sessions_there(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let (default, _) = storage(&root, cx);
        let default_before = tree(&default);
        assert!(!default_before.is_empty(), "the start put the local profile in the default folder");
        let team = a_sessions_folder(&root, "team sessions", "sess_team", cx);
        let team_before = tree(&team);
        assert!(!session_ids(&root, cx).contains(&"sess_team".to_string()));

        pick_folder("settings_sessions_folder_choose", Some(&team), cx);
        assert_eq!(stored(&root, cx).sessions_folder, team.display().to_string());
        assert!(session_ids(&root, cx).contains(&"sess_team".to_string()), "{:?}", session_ids(&root, cx));
        assert_eq!(storage(&root, cx), (team.clone(), None));
        assert_eq!(folder_in_use(&page, FolderSetting::Sessions, cx), (team.display().to_string(), false));
        assert!(cx.debug_bounds("settings_sessions_folder_reset").is_some());
        assert_eq!(page.read_with(cx, |p, _| p.reopenings), 1);
        // Nothing was moved, deleted or rewritten in either folder.
        assert_eq!((tree(&default), tree(&team)), (default_before, team_before));
        assert_eq!((toast(&root, cx), modal_count(&root, cx), banners(&root, cx)), (None, 0, Vec::new()));
    }

    // Dart opens the storage again after `setSessionsFolder`, also when
    // the folder is the one in use.
    #[gpui::test]
    fn choosing_the_folder_in_use_again_reads_it_again(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let team = a_sessions_folder(&root, "team", "sess_team", cx);
        pick_folder("settings_sessions_folder_choose", Some(&team), cx);
        // Another program puts a session there.
        a_sessions_folder(&root, "team", "sess_late", cx);
        assert!(!session_ids(&root, cx).contains(&"sess_late".to_string()));

        pick_folder("settings_sessions_folder_choose", Some(&team), cx);
        assert!(session_ids(&root, cx).contains(&"sess_late".to_string()), "{:?}", session_ids(&root, cx));
        assert_eq!(page.read_with(cx, |p, _| p.reopenings), 2);
    }

    #[gpui::test]
    fn use_default_goes_back_to_the_default_sessions_folder(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let home = (session_ids(&root, cx), storage(&root, cx));
        let team = a_sessions_folder(&root, "team", "sess_team", cx);
        pick_folder("settings_sessions_folder_choose", Some(&team), cx);
        assert_ne!(session_ids(&root, cx), home.0);

        click("settings_sessions_folder_reset", cx);
        assert_eq!(stored(&root, cx).sessions_folder, "");
        assert_eq!((session_ids(&root, cx), storage(&root, cx)), home);
        assert!(folder_in_use(&page, FolderSetting::Sessions, cx).1);
        assert!(cx.debug_bounds("settings_sessions_folder_reset").is_none());
        assert_eq!(page.read_with(cx, |p, _| p.reopenings), 2);
    }

    #[gpui::test]
    fn a_sessions_folder_that_is_a_file_makes_the_list_read_only_and_writes_nothing(cx: &mut TestAppContext) {
        use nexus_core::sessions::model::SessionProfile;
        let (root, _page, cx) = shown(cx);
        let home = storage(&root, cx);
        let default_before = tree(&home.0);
        let file = a_folder(&root, "stuff", cx).join("not-a-folder.txt");
        std::fs::write(&file, b"keep me").unwrap();
        assert_eq!(banners(&root, cx), Vec::<String>::new());

        pick_folder("settings_sessions_folder_choose", Some(&file), cx);
        // The setting is kept, as in Dart; the list says why it is empty…
        assert_eq!(stored(&root, cx).sessions_folder, file.display().to_string());
        assert!(storage(&root, cx).1.is_some(), "a file cannot be a sessions folder");
        // …and takes no session.
        {
            let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
            let mut m = sessions.lock().unwrap();
            let new = SessionProfile::new("sess_x".into(), "X".into(), chrono::Local::now().naive_local());
            assert!(m.create_session(new).is_err());
        }
        assert_eq!(std::fs::read(&file).unwrap(), b"keep me");
        assert_eq!(tree(&home.0), default_before);
        // The banner of the start is up, for the file.
        let up = banners(&root, cx);
        assert_eq!(up.len(), 1, "{up:?}");
        assert!(up[0].contains("not-a-folder.txt"), "{up:?}");

        // Back to the default folder: the banner goes with the problem.
        click("settings_sessions_folder_reset", cx);
        assert_eq!(storage(&root, cx), home);
        assert_eq!(banners(&root, cx), Vec::<String>::new());
    }

    #[gpui::test]
    fn a_cancelled_folder_picker_changes_nothing(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let before = (file(&root, cx), session_ids(&root, cx), storage(&root, cx));
        for (_, _, choose, _) in FOLDER_ROWS {
            pick_folder(choose, None, cx);
        }
        assert_eq!((file(&root, cx), session_ids(&root, cx), storage(&root, cx)), before);
        assert_eq!(page.read_with(cx, |p, _| p.reopenings), 0);
        assert_eq!(toast(&root, cx), None);
    }

    #[gpui::test]
    fn a_refused_save_does_not_reopen_the_sessions(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let before = (session_ids(&root, cx), storage(&root, cx));
        let team = a_sessions_folder(&root, "team", "sess_team", cx);
        refuse_writes(&root, cx);

        pick_folder("settings_sessions_folder_choose", Some(&team), cx);
        let told = toast(&root, cx).unwrap_or_default();
        assert!(told.starts_with("Settings were not saved: "), "{told}");
        assert_eq!(stored(&root, cx).sessions_folder, "");
        assert_eq!((session_ids(&root, cx), storage(&root, cx)), before);
        assert_eq!(page.read_with(cx, |p, _| p.reopenings), 0);
        assert!(folder_in_use(&page, FolderSetting::Sessions, cx).1);
        assert!(cx.debug_bounds("settings_sessions_folder_reset").is_none());
    }

    // The question about the sessions of the old single file is asked at
    // the start only, as in Dart.
    #[gpui::test]
    fn the_move_question_is_not_asked_after_a_folder_change(cx: &mut TestAppContext) {
        use nexus_core::sessions::manager::SessionManager;
        use nexus_core::sessions::model::SessionProfile;
        let mut legacy = PathBuf::new();
        let (root, _page, cx) = shown_with(cx, |paths| {
            let mut m = SessionManager::load(paths.legacy_sessions_file());
            m.create_session(SessionProfile::new("web".into(), "web01".into(), chrono::Local::now().naive_local())).unwrap();
            legacy = paths.legacy_sessions_file();
        });
        let pending = |cx: &mut VisualTestContext| {
            let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
            let m = sessions.lock().unwrap();
            m.pending_migration()
        };
        assert!(pending(cx).is_some(), "the start would ask");
        let before = std::fs::read(&legacy).unwrap();

        let other = a_folder(&root, "other", cx);
        pick_folder("settings_sessions_folder_choose", Some(&other), cx);
        assert_eq!(modal_count(&root, cx), 0, "no question now");
        assert!(pending(cx).is_some(), "it is asked at the next start");
        assert!(session_ids(&root, cx).contains(&"web".to_string()), "the old file is still the one in use");
        // Nothing is moved: the old file is as it was, the folder empty.
        assert_eq!(std::fs::read(&legacy).unwrap(), before);
        assert_eq!(tree(&other), Vec::new());
    }

    fn toast_kind(root: &Entity<Root>, cx: &mut VisualTestContext) -> Option<ToastKind> {
        root.read_with(cx, |r, _| r.toast_kind())
    }

    /// Scrolls the page as far down as it goes.
    fn scroll_to_end(cx: &mut VisualTestContext) {
        use gpui::{ScrollDelta, ScrollEvent, point};
        let page = cx.debug_bounds("settings_page").unwrap();
        cx.simulate_event(ScrollEvent {
            position: page.center(),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-100_000.0))),
            ..Default::default()
        });
        cx.run_until_parked();
    }

    /// An export of other sessions: `id`, and a local profile under
    /// another name than this app's.
    fn an_export(root: &Entity<Root>, id: &str, cx: &mut VisualTestContext) -> PathBuf {
        use nexus_core::sessions::manager::SessionManager;
        let folder = a_sessions_folder(root, "theirs", id, cx);
        let mut m = SessionManager::open_storage(folder.clone(), folder.join("no-legacy.json"));
        let mut local = m.sessions().iter().find(|s| s.id != id).expect("the seeded local profile").clone();
        local.name = "Their local".into();
        m.update_session(local).unwrap();
        let file = a_folder(root, "exports", cx).join("theirs.json");
        m.export_to_file(&file).unwrap();
        file
    }

    fn session_names(root: &Entity<Root>, cx: &mut VisualTestContext) -> Vec<(String, String)> {
        let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
        let m = sessions.lock().unwrap();
        let mut names: Vec<_> = m.sessions().iter().map(|s| (s.id.clone(), s.name.clone())).collect();
        names.sort();
        names
    }

    /// Presses `Import Sessions from JSON` and answers its picker.
    fn import(file: Option<&std::path::Path>, cx: &mut VisualTestContext) {
        click("settings_import_sessions", cx);
        assert!(cx.did_prompt_for_paths());
        let file = file.map(|f| f.to_path_buf());
        cx.simulate_path_prompt_response(move |options| {
            // One file, under the picker's own button.
            assert!(options.files && !options.directories && !options.multiple);
            assert_eq!(options.prompt, None);
            file.map(|f| vec![f])
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_notebook_typography_is_picked_and_reset(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        assert!(cx.debug_bounds("settings_notebook_preview").is_some());
        page.update(cx, |p, cx| p.pick_heading_size(28.0, cx));
        cx.run_until_parked();
        page.update(cx, |p, cx| p.toggle_render_markdown(cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).notebook_heading_size, 28.0);
        assert!(!stored(&root, cx).notebook_render_markdown);
        assert!(file(&root, cx).contains("notebook_heading_size: 28"));
        page.update(cx, |p, cx| p.reset_notebook_typography(cx));
        cx.run_until_parked();
        assert_eq!(stored(&root, cx).notebook_heading_size, 20.0);
        assert!(stored(&root, cx).notebook_render_markdown);
    }

    #[gpui::test]
    fn the_page_has_exactly_the_eleven_sections(cx: &mut TestAppContext) {
        let (_root, _page, cx) = shown(cx);
        let tops: Vec<_> = [
            "settings_section:Theme & Font",
            "settings_section:Session Tabs",
            "settings_section:Runbooks",
            "settings_section:Notebook Typography",
            "settings_section:Local Terminal",
            "settings_section:Logs",
            "settings_section:Startup & Sessions",
            "settings_section:Agents",
            "settings_section:File Transfers",
            "settings_section:Keyboard Shortcuts & Assistance",
            "settings_section:Export / Import Sessions",
        ]
        .into_iter()
        .map(|section| cx.debug_bounds(section).unwrap_or_else(|| panic!("{section}")).top())
        .collect();
        assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
        // The sections of Dart's screen whose features this app has not.
        assert!(cx.debug_bounds("settings_section:SSH Session Tab Beacon Indicator").is_none());
    }

    #[gpui::test]
    fn the_export_section_is_laid_out_as_dart_lays_it(cx: &mut TestAppContext) {
        let (_root, _page, cx) = shown(cx);
        // A window the page does not fit in.
        cx.simulate_resize(gpui::size(px(1000.0), px(420.0)));
        cx.run_until_parked();
        scroll_to_end(cx);
        let b = |selector: &'static str, cx: &mut VisualTestContext| {
            cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn"))
        };
        let (page, title) = (b("settings_page", cx), b("settings_section:Export / Import Sessions", cx));
        let (export, import) = (b("settings_export_sessions", cx), b("settings_import_sessions", cx));
        // 24 px under the tile of the section before, 8 px to the buttons.
        assert_eq!(title.top() - b("settings_shortcuts_tile", cx).bottom(), px(24.0));
        assert_eq!((export.top() - title.bottom(), import.top()), (px(8.0), export.top()));
        // A row from the left, 12 px between the two.
        assert_eq!((export.left() - page.left(), import.left() - export.right()), (px(24.0), px(12.0)));
        assert_eq!((export.size.height, import.size.height), (px(32.0), px(32.0)));
        // `.icon` buttons: 16 px before the icon, 24 px after the label.
        for (button, content) in [(export, "settings_export_sessions_content"), (import, "settings_import_sessions_content")] {
            let content = b(content, cx);
            assert_eq!((content.left() - button.left(), button.right() - content.right()), (px(16.0), px(24.0)));
        }
        // The page ends with its 24 px of padding, and nothing more.
        assert_eq!(page.bottom() - export.bottom(), px(24.0));
    }

    #[gpui::test]
    fn the_page_scrolls_in_a_short_window(cx: &mut TestAppContext) {
        let (_root, _page, cx) = shown(cx);
        cx.simulate_resize(gpui::size(px(1000.0), px(420.0)));
        cx.run_until_parked();
        let page = cx.debug_bounds("settings_page").unwrap();
        let first = cx.debug_bounds("settings_app_theme").unwrap();
        let last = cx.debug_bounds("settings_export_sessions").unwrap();
        assert!(first.top() > page.top() && first.bottom() < page.bottom(), "the top of the page is in view");
        assert!(last.top() > page.bottom(), "the end of the page is under the window");

        scroll_to_end(cx);
        let first = cx.debug_bounds("settings_app_theme").unwrap();
        let last = cx.debug_bounds("settings_export_sessions").unwrap();
        assert!(first.bottom() < page.top(), "the top of the page went up and out");
        assert_eq!(page.bottom() - last.bottom(), px(24.0));
        // What came into view can be pressed.
        click("settings_export_sessions", cx);
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn export_writes_the_sessions_to_the_picked_file(cx: &mut TestAppContext) {
        use nexus_core::sessions::manager::SessionManager;
        let (root, _page, cx) = shown(cx);
        assert_eq!(EXPORT_NAME, "nexus_fx_sessions.json");
        let documents = root.read_with(cx, |r, _| r.workspace().paths().documents().to_path_buf());
        let target = a_folder(&root, "exports", cx).join("my sessions.json");
        // A session with a password (one made up for this test).
        {
            use nexus_core::sessions::model::SessionProfile;
            let mut with_password = SessionProfile::new("sess_secret".into(), "secret".into(), chrono::Local::now().naive_local());
            with_password.password = "export-test-pw".into();
            let sessions = root.read_with(cx, |r, _| r.workspace().sessions());
            sessions.lock().unwrap().create_session(with_password).unwrap();
        }

        click("settings_export_sessions", cx);
        assert!(cx.did_prompt_for_new_path());
        let to = target.clone();
        cx.simulate_new_path_selection(move |directory| {
            // The save dialog opens in the Documents folder.
            assert_eq!(directory, documents);
            Some(to)
        });
        cx.run_until_parked();
        assert_eq!(toast(&root, cx), label(&format!("Exported to {}", target.display())));
        assert_eq!(toast_kind(&root, cx), Some(ToastKind::Success));

        // The file reads back as the sessions of the app.
        let elsewhere = a_folder(&root, "elsewhere", cx);
        let mut other = SessionManager::open_storage(elsewhere.clone(), elsewhere.join("no-legacy.json"));
        other.import_from_file(&target, false).unwrap();
        let mut read: Vec<_> = other.sessions().iter().map(|s| (s.id.clone(), s.name.clone())).collect();
        read.sort();
        assert_eq!(read, session_names(&root, cx));
        assert!(read.iter().any(|(id, _)| id == "sess_secret"), "{read:?}");
        // The password is in the file as the session files hold it.
        let text = std::fs::read_to_string(&target).unwrap();
        assert!(text.contains("\"password\": \"enc:v1:") && !text.contains("export-test-pw"));
    }

    #[gpui::test]
    fn a_cancelled_export_writes_nothing_and_says_nothing(cx: &mut TestAppContext) {
        let (root, _page, cx) = shown(cx);
        let documents = root.read_with(cx, |r, _| r.workspace().paths().documents().to_path_buf());
        let before = tree(&documents);
        click("settings_export_sessions", cx);
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        assert_eq!((toast(&root, cx), tree(&documents)), (None, before));
    }

    #[gpui::test]
    fn import_adds_the_new_sessions_and_keeps_the_local_ones(cx: &mut TestAppContext) {
        let (root, _page, cx) = shown(cx);
        let before = session_names(&root, cx);
        let (folder, _) = storage(&root, cx);
        let files_before = tree(&folder).len();
        let file = an_export(&root, "sess_theirs", cx);

        import(Some(&file), cx);
        assert_eq!(toast(&root, cx), label(&format!("Imported sessions from {}", file.display())));
        assert_eq!(toast_kind(&root, cx), Some(ToastKind::Success));
        // The new id came in; the id this app has kept its own name.
        let mut expected = before.clone();
        expected.push(("sess_theirs".into(), "sess_theirs".into()));
        expected.sort();
        assert_eq!(session_names(&root, cx), expected);
        assert!(before.iter().all(|(_, name)| name != "Their local"));
        // It is written to the sessions folder.
        assert_eq!(tree(&folder).len(), files_before + 1);
    }

    #[gpui::test]
    fn importing_a_file_that_is_not_a_sessions_export_changes_nothing(cx: &mut TestAppContext) {
        let (root, _page, cx) = shown(cx);
        let (folder, _) = storage(&root, cx);
        let before = (session_names(&root, cx), tree(&folder));
        let file = a_folder(&root, "exports", cx).join("notes.json");
        std::fs::write(&file, b"these are not sessions").unwrap();

        import(Some(&file), cx);
        let told = toast(&root, cx).unwrap_or_default();
        assert!(!told.is_empty() && !told.starts_with("Imported"), "{told}");
        assert_eq!(toast_kind(&root, cx), Some(ToastKind::Error));
        assert_eq!((session_names(&root, cx), tree(&folder)), before);
        assert_eq!(std::fs::read(&file).unwrap(), b"these are not sessions");
    }

    #[gpui::test]
    fn importing_while_the_sessions_list_is_read_only_is_refused(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        let export = an_export(&root, "sess_theirs", cx);
        let export_before = std::fs::read(&export).unwrap();
        // A sessions folder that is a file: the list is read-only.
        let not_a_folder = a_folder(&root, "stuff", cx).join("not-a-folder.txt");
        std::fs::write(&not_a_folder, b"keep me").unwrap();
        let setting = not_a_folder.display().to_string();
        store_and_sync(&root, &page, cx, move |s| s.sessions_folder = setting.clone());
        root.read_with(cx, |r, _| r.workspace().reopen_sessions());
        assert!(storage(&root, cx).1.is_some());

        import(Some(&export), cx);
        assert_eq!(toast_kind(&root, cx), Some(ToastKind::Error), "{:?}", toast(&root, cx));
        assert_eq!(session_names(&root, cx), Vec::new());
        assert_eq!(std::fs::read(&not_a_folder).unwrap(), b"keep me");

        // And nothing is exported from a list that could not be read: an
        // empty export would look like one of no sessions.
        cx.executor().advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert_eq!(toast(&root, cx), None, "the first toast is over");
        let target = a_folder(&root, "exports", cx).join("empty.json");
        click("settings_export_sessions", cx);
        let to = target.clone();
        cx.simulate_new_path_selection(move |_| Some(to));
        cx.run_until_parked();
        assert_eq!(toast_kind(&root, cx), Some(ToastKind::Error), "{:?}", toast(&root, cx));
        assert!(!target.exists());
        assert_eq!(std::fs::read(&export).unwrap(), export_before);
    }

    #[gpui::test]
    fn a_cancelled_import_changes_nothing(cx: &mut TestAppContext) {
        let (root, _page, cx) = shown(cx);
        let (folder, _) = storage(&root, cx);
        let before = (session_names(&root, cx), tree(&folder));
        import(None, cx);
        assert_eq!((session_names(&root, cx), tree(&folder)), before);
        assert_eq!(toast(&root, cx), None);
    }

    fn inside(selector: &'static str, cx: &mut VisualTestContext) -> bool {
        let page = cx.debug_bounds("settings_page").unwrap();
        let at = cx.debug_bounds(selector).unwrap();
        at.top() >= page.top() && at.bottom() <= page.bottom()
    }

    /// App Theme, Terminal Theme, Terminal Font, the sizes, "−", "+".
    #[gpui::test]
    fn tab_walks_the_controls_of_the_page(cx: &mut TestAppContext) {
        let (root, _page, cx) = shown(cx);
        let before = stored(&root, cx).nexus_terminal_font_size;
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 1, "the list of App Theme");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.simulate_keystrokes("tab tab tab tab tab");
        press_and_release(cx, "space");
        assert_eq!(stored(&root, cx).nexus_terminal_font_size, before + 1.0);
        cx.simulate_keystrokes("shift-tab");
        press_and_release(cx, "enter");
        press_and_release(cx, "enter");
        assert_eq!(stored(&root, cx).nexus_terminal_font_size, before - 1.0);
    }

    #[gpui::test]
    fn shift_tab_goes_to_the_end_of_the_page_and_scrolls_there(cx: &mut TestAppContext) {
        let (root, _page, cx) = shown(cx);
        assert!(!inside("settings_import_sessions", cx), "it starts out of view");
        cx.simulate_keystrokes("shift-tab");
        cx.run_until_parked();
        assert!(inside("settings_import_sessions", cx));
        // Export, then View Shortcuts: a Material button from the keyboard.
        cx.simulate_keystrokes("shift-tab shift-tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 1);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        // Round to the first control, and back up to it.
        cx.simulate_keystrokes("tab tab tab");
        cx.run_until_parked();
        assert!(inside("settings_app_theme", cx));
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 1);
    }

    /// `Use Default` goes away once pressed; the keyboard stays on the page.
    #[gpui::test]
    fn a_button_that_goes_away_leaves_the_keyboard_on_the_page(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        page.update(cx, |p, cx| p.save(|s| s.local_shell = "cmd.exe".into(), cx));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let focus = page.read(cx).local_shell.input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("tab tab");
        press_and_release(cx, "enter");
        assert_eq!(stored(&root, cx).local_shell, "");
        assert!(cx.update(|window, cx| page.read(cx).holds_focus(window, cx)));
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 1, "Tab starts at the first control again");
    }

    #[gpui::test]
    fn a_hidden_page_does_not_keep_the_keyboard_on_a_button(cx: &mut TestAppContext) {
        let (root, page, cx) = shown(cx);
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        assert!(cx.update(|window, cx| page.read(cx).holds_focus(window, cx)));
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 0, "nothing of the hidden page is pressed");
        assert!(!cx.update(|window, cx| page.read(cx).holds_focus(window, cx)));
    }
}
