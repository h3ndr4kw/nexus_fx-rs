use crate::models::session_models::{SessionProfile, SessionProtocol};
use crate::services::session_manager::SessionManagerError;
use crate::state::session_store::SessionStore;
use crate::state::settings_store::SettingsStore;
use crate::theme::app_theme::{AppThemeType, NexusTerminalFontFamily};
use crate::theme::terminal_theme::NexusTerminalThemeMode;
use crate::ui::file_explorer_placeholder_view::FileExplorerPlaceholderView;
use crate::ui::nexus_workspace_view::NexusPaneState;
use crate::ui::session_properties_modal::SessionPropertiesModal;
use crate::ui::sessions_view::SessionsViewState;
use crate::ui::settings_view::SettingsView;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppTab {
    Sessions,
    #[default]
    Nexus,
    FileExplorer,
    Settings,
}

impl AppTab {
    pub const ALL: &'static [AppTab] = &[
        AppTab::Nexus,
        AppTab::FileExplorer,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Sessions => "Sessions",
            Self::Nexus => "Nexus",
            Self::FileExplorer => "File Explorer",
            Self::Settings => "Settings",
        }
    }
}

pub struct MainWorkspaceState {
    pub session_store: SessionStore,
    pub settings_store: SettingsStore,
    pub selected_tab: AppTab,
    pub previous_tab: AppTab,
    pub is_sidebar_visible: bool,
    pub show_startup_sessions_modal: bool,
    pub show_keyboard_shortcuts_modal: bool,
    pub sessions_tab_state: SessionsViewState,
    pub startup_dialog_state: SessionsViewState,
    pub active_properties_modal: Option<SessionPropertiesModal>,
    pub nexus_state: NexusPaneState,
    pub file_explorer_view: FileExplorerPlaceholderView,
    pub settings_view: SettingsView,
}

impl MainWorkspaceState {
    pub fn new(session_store: SessionStore, settings_store: SettingsStore) -> Self {
        let show_startup = settings_store.show_session_dialog_at_startup();
        let file_explorer_view = FileExplorerPlaceholderView::new(session_store.manager());
        let settings_view = SettingsView::new(settings_store.service());

        let mut startup_dialog_state = SessionsViewState::default();
        startup_dialog_state.is_dialog_mode = true;
        startup_dialog_state.show_at_startup = show_startup;

        let mut nexus_state = NexusPaneState::default();
        nexus_state.global_ssh_logging_enabled = settings_store.ssh_logging_enabled();

        Self {
            session_store,
            settings_store,
            selected_tab: AppTab::Nexus,
            previous_tab: AppTab::Nexus,
            is_sidebar_visible: true,
            show_startup_sessions_modal: show_startup,
            show_keyboard_shortcuts_modal: false,
            sessions_tab_state: SessionsViewState::default(),
            startup_dialog_state,
            active_properties_modal: None,
            nexus_state,
            file_explorer_view,
            settings_view,
        }
    }

    pub fn toggle_settings(&mut self) {
        if self.selected_tab == AppTab::Settings {
            self.selected_tab = self.previous_tab;
        } else {
            self.previous_tab = self.selected_tab;
            self.selected_tab = AppTab::Settings;
        }
    }

    pub fn toggle_primary_sidebar(&mut self) {
        self.is_sidebar_visible = !self.is_sidebar_visible;
    }

    pub fn toggle_secondary_sidebar(&mut self) {
        self.nexus_state.runbook_sidebar.is_visible = !self.nexus_state.runbook_sidebar.is_visible;
    }

    pub fn toggle_keyboard_shortcuts(&mut self) {
        self.show_keyboard_shortcuts_modal = !self.show_keyboard_shortcuts_modal;
    }

    pub fn connect_session(&mut self, session: &SessionProfile, open_in_right_split: bool) {
        if self
            .nexus_state
            .open_session(self.session_store.manager(), session, open_in_right_split)
            .is_ok()
        {
            self.selected_tab = AppTab::Nexus;
            self.show_startup_sessions_modal = false;
        }
    }

    pub fn open_session_in_file_explorer(&mut self, session: &SessionProfile) {
        if session.protocol != SessionProtocol::Ssh {
            return;
        }
        self.file_explorer_view
            .open_session_on_right(self.session_store.manager(), session);
        self.selected_tab = AppTab::FileExplorer;
        self.show_startup_sessions_modal = false;
    }

    pub fn open_new_session_modal(&mut self, parent_folder_id: Option<String>) {
        let mut draft = SessionProfile::new_ssh("New Session", "", 22, "root");
        draft.parent_id = parent_folder_id;
        self.active_properties_modal = Some(SessionPropertiesModal::new(
            draft,
            self.session_store.manager(),
        ));
    }

    pub fn open_edit_session_modal(&mut self, session_id: &str) {
        if let Some(existing) = self.session_store.manager().get_session(session_id).cloned() {
            self.active_properties_modal = Some(SessionPropertiesModal::new(
                existing,
                self.session_store.manager(),
            ));
        }
    }

    pub fn confirm_properties_modal(
        &mut self,
        connect_now: bool,
    ) -> Result<SessionProfile, SessionManagerError> {
        let Some(modal) = &mut self.active_properties_modal else {
            return Err(SessionManagerError::Validation("No active modal".into()));
        };
        let validated = modal.validate(self.session_store.manager())?;
        let is_new = modal.is_new;

        if is_new {
            self.session_store.create_session(validated.clone());
        } else {
            self.session_store.update_session(validated.clone())?;
        }
        self.file_explorer_view
            .refresh_targets(self.session_store.manager());
        self.active_properties_modal = None;

        if connect_now {
            self.connect_session(&validated, false);
        }
        Ok(validated)
    }

    pub fn cancel_properties_modal(&mut self) {
        self.active_properties_modal = None;
    }

    pub fn apply_selected_theme(&mut self, theme: AppThemeType) {
        self.settings_store.set_app_theme(theme);
        self.settings_view.theme_dropdown.selected_item = Some(theme);
        self.settings_view.theme_dropdown.is_open = false;
    }

    pub fn apply_selected_terminal_theme(&mut self, mode: NexusTerminalThemeMode) {
        self.settings_store.set_terminal_theme_mode(mode);
        self.settings_view.terminal_theme_dropdown.selected_item = Some(mode);
        self.settings_view.terminal_theme_dropdown.is_open = false;
    }

    pub fn apply_selected_font(&mut self, font: NexusTerminalFontFamily) {
        self.settings_store.set_terminal_font_family(font);
        self.settings_view.font_dropdown.selected_item = Some(font);
        self.settings_view.font_dropdown.is_open = false;
    }

    pub fn toggle_startup_dialog_setting(&mut self) {
        let next = !self.settings_store.show_session_dialog_at_startup();
        self.settings_store.set_show_session_dialog_at_startup(next);
        self.startup_dialog_state.show_at_startup = next;
    }

    pub fn toggle_ssh_logging_setting(&mut self) {
        let next = !self.settings_store.ssh_logging_enabled();
        self.settings_store.set_ssh_logging_enabled(next);
        self.nexus_state.global_ssh_logging_enabled = next;
    }

    pub fn create_new_folder(&mut self, is_startup_modal: bool) {
        let parent_id = if is_startup_modal {
            self.startup_dialog_state.current_folder_id.clone()
        } else {
            self.sessions_tab_state.current_folder_id.clone()
        };
        self.session_store.create_folder("New Folder", parent_id, "");
    }

    pub fn create_new_session(&mut self, is_startup_modal: bool) {
        let parent_id = if is_startup_modal {
            self.startup_dialog_state.current_folder_id.clone()
        } else {
            self.sessions_tab_state.current_folder_id.clone()
        };
        self.open_new_session_modal(parent_id);
    }

    pub fn connect_selected_session(&mut self, is_startup_modal: bool) {
        let selected_id = if is_startup_modal {
            self.startup_dialog_state.selected_session_id.clone()
        } else {
            self.sessions_tab_state.selected_session_id.clone()
        };

        if let Some(id) = selected_id {
            if let Some(s) = self.session_store.manager().get_session(&id).cloned() {
                self.connect_session(&s, false);
            }
        } else if let Some(s) = self.session_store.manager().sessions().first().cloned() {
            self.connect_session(&s, false);
        }
    }

    pub fn edit_selected_session(&mut self, is_startup_modal: bool) {
        let selected_id = if is_startup_modal {
            self.startup_dialog_state.selected_session_id.clone()
        } else {
            self.sessions_tab_state.selected_session_id.clone()
        };
        if let Some(id) = selected_id {
            self.open_edit_session_modal(&id);
        }
    }

    pub fn delete_selected_session_or_folder(&mut self, is_startup_modal: bool) {
        let (selected_sess, selected_folder) = if is_startup_modal {
            (
                self.startup_dialog_state.selected_session_id.clone(),
                self.startup_dialog_state.selected_folder_id.clone(),
            )
        } else {
            (
                self.sessions_tab_state.selected_session_id.clone(),
                self.sessions_tab_state.selected_folder_id.clone(),
            )
        };

        if let Some(sid) = selected_sess {
            self.session_store.delete_session(&sid);
            if is_startup_modal {
                self.startup_dialog_state.selected_session_id = None;
            } else {
                self.sessions_tab_state.selected_session_id = None;
            }
        } else if let Some(fid) = selected_folder {
            self.session_store.delete_folder(&fid);
            if is_startup_modal {
                self.startup_dialog_state.selected_folder_id = None;
            } else {
                self.sessions_tab_state.selected_folder_id = None;
            }
        }
    }

    pub fn cut_selected(&mut self, is_startup_modal: bool) {
        let state = if is_startup_modal {
            &self.startup_dialog_state
        } else {
            &self.sessions_tab_state
        };
        if let Some(sid) = &state.selected_session_id {
            self.session_store.cut_session(sid);
        } else if let Some(fid) = &state.selected_folder_id {
            self.session_store.cut_folder(fid);
        }
    }

    pub fn copy_selected(&mut self, is_startup_modal: bool) {
        let state = if is_startup_modal {
            &self.startup_dialog_state
        } else {
            &self.sessions_tab_state
        };
        if let Some(sid) = &state.selected_session_id {
            self.session_store.copy_session(sid);
        } else if let Some(fid) = &state.selected_folder_id {
            self.session_store.copy_folder(fid);
        }
    }

    pub fn paste_clipboard(&mut self, is_startup_modal: bool) {
        let target_folder = if is_startup_modal {
            self.startup_dialog_state.current_folder_id.clone()
        } else {
            self.sessions_tab_state.current_folder_id.clone()
        };
        let _ = self.session_store.paste(target_folder);
    }

    pub fn navigate_up_folder(&mut self, is_startup_modal: bool) {
        let mgr = self.session_store.manager().clone();
        if is_startup_modal {
            self.startup_dialog_state.navigate_up(&mgr);
        } else {
            self.sessions_tab_state.navigate_up(&mgr);
        }
    }

    pub fn select_or_open_folder(&mut self, folder_id: &str, is_startup_modal: bool) {
        let state = if is_startup_modal {
            &mut self.startup_dialog_state
        } else {
            &mut self.sessions_tab_state
        };
        if state.selected_folder_id.as_deref() == Some(folder_id) {
            state.navigate_to_folder(Some(folder_id.to_string()));
        } else {
            state.selected_folder_id = Some(folder_id.to_string());
            state.selected_session_id = None;
        }
    }

    pub fn select_or_connect_session(&mut self, session_id: &str, is_startup_modal: bool) {
        let is_already_selected = if is_startup_modal {
            self.startup_dialog_state.selected_session_id.as_deref() == Some(session_id)
        } else {
            self.sessions_tab_state.selected_session_id.as_deref() == Some(session_id)
        };

        if is_already_selected {
            if let Some(s) = self.session_store.manager().get_session(session_id).cloned() {
                self.connect_session(&s, false);
            }
        } else {
            let state = if is_startup_modal {
                &mut self.startup_dialog_state
            } else {
                &mut self.sessions_tab_state
            };
            state.selected_session_id = Some(session_id.to_string());
            state.selected_folder_id = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::app_theme::AppThemeType;

    #[test]
    fn workspace_interactive_handlers_manage_sessions_modals_and_settings() {
        let mut ws = MainWorkspaceState::new(
            SessionStore::new_in_memory(),
            SettingsStore::new_in_memory(),
        );
        // Defaults to Nexus terminal tab matching updated nexus_fx
        assert_eq!(ws.selected_tab, AppTab::Nexus);
        assert_eq!(AppTab::ALL, &[AppTab::Nexus, AppTab::FileExplorer]);

        // Toggle Settings and verify it remembers previous tab
        ws.toggle_settings();
        assert_eq!(ws.selected_tab, AppTab::Settings);
        ws.toggle_settings();
        assert_eq!(ws.selected_tab, AppTab::Nexus);

        // Toggle Sidebars and Keyboard Shortcuts
        assert!(ws.is_sidebar_visible);
        ws.toggle_primary_sidebar();
        assert!(!ws.is_sidebar_visible);
        ws.toggle_primary_sidebar();
        assert!(ws.is_sidebar_visible);

        assert!(!ws.nexus_state.runbook_sidebar.is_visible);
        ws.toggle_secondary_sidebar();
        assert!(ws.nexus_state.runbook_sidebar.is_visible);

        assert!(!ws.show_keyboard_shortcuts_modal);
        ws.toggle_keyboard_shortcuts();
        assert!(ws.show_keyboard_shortcuts_modal);
        ws.toggle_keyboard_shortcuts();
        assert!(!ws.show_keyboard_shortcuts_modal);

        ws.open_new_session_modal(None);
        assert!(ws.active_properties_modal.is_some());

        if let Some(modal) = &mut ws.active_properties_modal {
            modal.draft.name = "PROD_OAM".to_string();
            modal.draft.host = "10.20.30.40".to_string();
        }
        assert!(ws.confirm_properties_modal(true).is_ok());
        assert!(ws.active_properties_modal.is_none());
        assert_eq!(ws.selected_tab, AppTab::Nexus);
        assert_eq!(ws.nexus_state.left_tabs.len(), 1);

        ws.apply_selected_theme(AppThemeType::Dracula);
        assert_eq!(ws.settings_store.app_theme(), AppThemeType::Dracula);
    }
}

#[cfg(feature = "gui")]
pub mod gpui_workspace {
    use super::*;
    use crate::theme::app_theme::AppPalette;
    use crate::ui::file_explorer_placeholder_view::gpui_view::render_file_explorer_placeholder;
    use crate::ui::nexus_workspace_view::gpui_view::render_nexus_workspace;
    use crate::ui::session_properties_modal::gpui_view::render_session_properties_modal;
    use crate::ui::sessions_view::gpui_view::render_sessions_table;
    use crate::ui::settings_view::gpui_view::render_settings_view;
    use crate::ui::widgets::window_caption_buttons::render_window_caption_buttons;
    use gpui::prelude::*;
    use gpui::{div, px, rgb, Context, FontWeight, MouseButton, SharedString, Window};

    pub struct MainWorkspace {
        pub state: MainWorkspaceState,
        pub focus_handle: gpui::FocusHandle,
    }

    impl MainWorkspace {
        pub fn new(state: MainWorkspaceState, cx: &mut Context<Self>) -> Self {
            // Repaint periodically while the Nexus tab is open so live terminal output shows up.
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(33))
                        .await;
                    let alive = this
                        .update(cx, |this, cx| {
                            if this.state.selected_tab == AppTab::Nexus {
                                cx.notify();
                            }
                        })
                        .is_ok();
                    if !alive {
                        break;
                    }
                }
            })
            .detach();
            Self {
                state,
                focus_handle: cx.focus_handle(),
            }
        }

        pub fn handle_key_down(&mut self, ev: &gpui::KeyDownEvent) -> bool {
            let key = ev.keystroke.key.as_str();
            let mods = &ev.keystroke.modifiers;

            // Global shortcut Alt+1: Toggle Session Manager
            if mods.alt && !mods.control && key == "1" {
                self.state.show_startup_sessions_modal = !self.state.show_startup_sessions_modal;
                return true;
            }

            // Global shortcut Ctrl+B / Ctrl+Shift+B: Toggle Sidebars
            if (mods.control || mods.platform) && !mods.alt && key.eq_ignore_ascii_case("b") {
                if mods.shift {
                    if self.state.selected_tab == AppTab::Nexus {
                        self.state.toggle_secondary_sidebar();
                        return true;
                    }
                } else {
                    self.state.toggle_primary_sidebar();
                    return true;
                }
            }

            // Global shortcut Ctrl+,: Toggle Settings
            if (mods.control || mods.platform) && !mods.alt && key == "," {
                self.state.toggle_settings();
                return true;
            }

            // Global shortcut F1 or Ctrl+/: Toggle Keyboard Shortcuts
            if key == "f1" || ((mods.control || mods.platform) && key == "/") {
                self.state.toggle_keyboard_shortcuts();
                return true;
            }

            // Escape priority order: Properties Modal -> Shortcuts Modal -> Session Manager Modal
            if key == "escape" {
                if let Some(modal) = &mut self.state.active_properties_modal {
                    if modal.active_dropdown.is_none() {
                        self.state.cancel_properties_modal();
                        return true;
                    }
                }
                if self.state.show_keyboard_shortcuts_modal {
                    self.state.show_keyboard_shortcuts_modal = false;
                    return true;
                }
                if self.state.show_startup_sessions_modal {
                    self.state.show_startup_sessions_modal = false;
                    return true;
                }
            }

            if let Some(modal) = &mut self.state.active_properties_modal {
                if key == "enter" && modal.active_dropdown.is_none() {
                    let _ = self.state.confirm_properties_modal(false);
                    return true;
                }
                return modal.handle_key_down(ev);
            }

            if self.state.selected_tab == AppTab::Nexus {
                if key == "f6" {
                    self.state.nexus_state.toggle_pane_focus();
                    return true;
                }

                // Keyboard shortcuts for Nexus tabs:
                if (mods.control || mods.platform) && !mods.alt {
                    // Next Tab: Ctrl+Tab or Ctrl+PageDown
                    if key == "tab" || key == "pagedown" {
                        if mods.shift {
                            self.state.nexus_state.select_prev_tab();
                        } else {
                            self.state.nexus_state.select_next_tab();
                        }
                        return true;
                    }

                    // Prev Tab: Ctrl+PageUp
                    if key == "pageup" {
                        self.state.nexus_state.select_prev_tab();
                        return true;
                    }

                    // Close Tab: Ctrl+W, Ctrl+Shift+W, Ctrl+F4
                    if key.eq_ignore_ascii_case("w") || key == "f4" {
                        self.state.nexus_state.close_active_tab();
                        return true;
                    }

                    // Direct Jump: Ctrl+1 .. Ctrl+9
                    if !mods.shift {
                        if let Ok(num) = key.parse::<usize>() {
                            if (1..=9).contains(&num) {
                                let idx = num - 1;
                                let is_right = self.state.nexus_state.is_split_view
                                    && self.state.nexus_state.focus_right_pane;
                                self.state.nexus_state.select_tab_by_index(is_right, idx);
                                return true;
                            }
                        }
                    }
                }

                if let Some(data) = terminal_key_to_input(ev) {
                    return self.state.nexus_state.send_key_to_focused(&data);
                }
            }
            false
        }
    }

    /// Translates a GPUI key event into the byte sequence a terminal expects.
    fn terminal_key_to_input(ev: &gpui::KeyDownEvent) -> Option<String> {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let mods = &ks.modifiers;

        let special = match key {
            "enter" => Some("\r"),
            "backspace" => Some("\x7f"),
            "tab" if mods.shift => Some("\x1b[Z"),
            "tab" => Some("\t"),
            "escape" => Some("\x1b"),
            "up" => Some("\x1b[A"),
            "down" => Some("\x1b[B"),
            "right" => Some("\x1b[C"),
            "left" => Some("\x1b[D"),
            "home" => Some("\x1b[H"),
            "end" => Some("\x1b[F"),
            "delete" => Some("\x1b[3~"),
            "pageup" => Some("\x1b[5~"),
            "pagedown" => Some("\x1b[6~"),
            "space" if !mods.control => Some(" "),
            _ => None,
        };
        if let Some(s) = special {
            return Some(s.to_string());
        }

        if mods.control && !mods.alt && !mods.platform {
            let mut chars = key.chars();
            if let (Some(c), None) = (chars.next(), chars.next())
                && c.is_ascii_alphabetic()
            {
                return Some(((c.to_ascii_lowercase() as u8 - b'a' + 1) as char).to_string());
            }
            return match key {
                "space" | "@" => Some("\0".to_string()),
                "[" => Some("\x1b".to_string()),
                "\\" => Some("\x1c".to_string()),
                "]" => Some("\x1d".to_string()),
                _ => None,
            };
        }

        if mods.platform {
            return None;
        }

        let text = ks.key_char.as_deref().filter(|s| !s.is_empty())?;
        Some(if mods.alt {
            format!("\x1b{text}")
        } else {
            text.to_string()
        })
    }

    impl Render for MainWorkspace {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            window.focus(&self.focus_handle, cx);
            let palette = self.state.settings_store.active_palette();

            let is_settings = self.state.selected_tab == AppTab::Settings;
            let is_nexus = self.state.selected_tab == AppTab::Nexus;

            let mut right_controls = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                // Session Manager (Alt+1)
                .child(
                    div()
                        .h(px(28.0))
                        .px(px(8.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(rgb(palette.surface_color))
                        .border_1()
                        .border_color(rgb(palette.input_border_color))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_color))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.show_startup_sessions_modal = true;
                                cx.notify();
                            }),
                        )
                        .child("⊞ Session Manager"),
                )
                // Settings button (gear)
                .child(
                    div()
                        .w(px(30.0))
                        .h(px(28.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(rgb(if is_settings {
                            palette.surface_color
                        } else {
                            palette.surface_secondary
                        }))
                        .border_1()
                        .border_color(rgb(if is_settings {
                            palette.primary_color
                        } else {
                            palette.input_border_color
                        }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .text_color(rgb(if is_settings {
                            palette.primary_color
                        } else {
                            palette.text_color
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.toggle_settings();
                                cx.notify();
                            }),
                        )
                        .child("⚙"),
                )
                // Vertical divider
                .child(
                    div()
                        .w(px(1.0))
                        .h(px(16.0))
                        .mx(px(2.0))
                        .bg(rgb(palette.input_border_color)),
                )
                // Primary Sidebar Toggle (Left Sidebar)
                .child(
                    div()
                        .w(px(30.0))
                        .h(px(28.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(rgb(palette.surface_secondary))
                        .border_1()
                        .border_color(rgb(palette.input_border_color))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .text_color(rgb(if self.state.is_sidebar_visible {
                            palette.primary_color
                        } else {
                            palette.text_muted
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.toggle_primary_sidebar();
                                cx.notify();
                            }),
                        )
                        .child("◧"),
                );

            // Secondary Sidebar Toggle (Runbook) only visible when on Nexus tab
            if is_nexus {
                right_controls = right_controls.child(
                    div()
                        .w(px(30.0))
                        .h(px(28.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(rgb(palette.surface_secondary))
                        .border_1()
                        .border_color(rgb(palette.input_border_color))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .text_color(rgb(if self.state.nexus_state.runbook_sidebar.is_visible {
                            palette.primary_color
                        } else {
                            palette.text_muted
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.toggle_secondary_sidebar();
                                cx.notify();
                            }),
                        )
                        .child("◨"),
                );
            }

            // Keyboard Shortcuts button
            right_controls = right_controls
                .child(
                    div()
                        .w(px(30.0))
                        .h(px(28.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(rgb(palette.surface_secondary))
                        .border_1()
                        .border_color(rgb(palette.input_border_color))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .text_color(rgb(palette.text_color))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.toggle_keyboard_shortcuts();
                                cx.notify();
                            }),
                        )
                        .child("⌨"),
                )
                .child(render_window_caption_buttons(window, palette, cx));

            let title_bar = div()
                .h(px(38.0))
                .px(px(12.0))
                .bg(rgb(palette.background))
                .border_b_1()
                .border_color(rgb(palette.input_border_color))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(16.0))
                                .text_color(rgb(palette.primary_color))
                                .child("⚡"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(palette.text_primary))
                                .child("NexusFX"),
                        ),
                )
                .child(div().flex_1())
                .child(right_controls);

            let mut sidebar = div()
                .w(px(170.0))
                .h_full()
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(rgb(palette.surface_secondary))
                .border_1()
                .border_color(rgb(palette.input_border_color))
                .flex()
                .flex_col()
                .gap(px(3.0));

            for tab in [AppTab::Nexus, AppTab::FileExplorer] {
                let is_selected = self.state.selected_tab == tab;
                let icon_str = match tab {
                    AppTab::Nexus => ">_ ",
                    AppTab::FileExplorer => "📁 ",
                    _ => "",
                };
                sidebar = sidebar.child(
                    div()
                        .h(px(36.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(rgb(if is_selected {
                            palette.surface_color
                        } else {
                            palette.surface_secondary
                        }))
                        .border_1()
                        .border_color(rgb(if is_selected {
                            palette.primary_color
                        } else {
                            palette.surface_secondary
                        }))
                        .text_size(px(12.0))
                        .font_weight(if is_selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgb(if is_selected {
                            palette.primary_color
                        } else {
                            palette.text_primary
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _win, cx| {
                                this.state.selected_tab = tab;
                                cx.notify();
                            }),
                        )
                        .child(format!("{}{}", icon_str, tab.label())),
                );
            }

            let active_body = match self.state.selected_tab {
                AppTab::Sessions => render_sessions_table(
                    self,
                    false,
                    palette,
                    cx,
                ),
                AppTab::Nexus => render_nexus_workspace(
                    &self.state.nexus_state,
                    palette,
                    self.state.settings_store.active_terminal_palette(),
                    self.state.settings_store.terminal_font_family(),
                    cx,
                ),
                AppTab::FileExplorer => {
                    render_file_explorer_placeholder(&self.state.file_explorer_view, palette)
                }
                AppTab::Settings => render_settings_view(
                    &self.state.settings_view,
                    self.state.settings_store.show_session_dialog_at_startup(),
                    self.state.settings_store.ssh_logging_enabled(),
                    palette,
                    cx,
                ),
            };

            let mut main_row = div()
                .flex_1()
                .flex()
                .p(px(3.0))
                .gap(px(3.0));

            if self.state.is_sidebar_visible {
                main_row = main_row.child(sidebar);
            }
            main_row = main_row.child(
                div()
                    .flex_1()
                    .rounded(px(8.0))
                    .bg(rgb(palette.surface_color))
                    .border_1()
                    .border_color(rgb(palette.input_border_color))
                    .overflow_hidden()
                    .child(active_body),
            );

            let mut root = div()
                .size_full()
                .relative()
                .track_focus(&self.focus_handle)
                .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _win, cx| {
                    if this.handle_key_down(ev) {
                        cx.notify();
                    }
                }))
                .flex()
                .flex_col()
                .bg(rgb(palette.background))
                .child(title_bar)
                .child(main_row);

            if let Some(modal) = &self.state.active_properties_modal {
                root = root.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .bg(rgb(0x000000 & 0x77FFFFFF))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(render_session_properties_modal(modal, palette, cx)),
                );
            } else if self.state.show_startup_sessions_modal {
                root = root.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .bg(rgb(0x000000 & 0x77FFFFFF))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w(px(880.0))
                                .h(px(540.0))
                                .rounded(px(6.0))
                                .bg(rgb(palette.surface_color))
                                .border_1()
                                .border_color(rgb(palette.primary_color))
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .px(px(14.0))
                                        .py(px(10.0))
                                        .bg(rgb(palette.surface_secondary))
                                        .border_b_1()
                                        .border_color(rgb(palette.input_border_color))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(palette.text_primary))
                                                .child(SharedString::from(
                                                    "Session Manager",
                                                )),
                                        )
                                        .child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .bg(rgb(palette.surface_color))
                                                .border_1()
                                                .border_color(rgb(palette.input_border_color))
                                                .text_size(px(11.0))
                                                .text_color(rgb(palette.error_color))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _ev, _win, cx| {
                                                        this.state.show_startup_sessions_modal =
                                                            false;
                                                        cx.notify();
                                                    }),
                                                )
                                                .child("Close ✕"),
                                        ),
                                )
                                .child(div().flex_1().child(render_sessions_table(
                                    self,
                                    true,
                                    palette,
                                    cx,
                                ))),
                        ),
                );
            } else if self.state.show_keyboard_shortcuts_modal {
                root = root.child(render_keyboard_shortcuts_modal(palette, cx));
            }

            root
        }
    }

    fn render_keyboard_shortcuts_modal(
        palette: AppPalette,
        cx: &mut Context<MainWorkspace>,
    ) -> gpui::Div {
        let shortcuts = [
            ("Alt + 1", "Session Manager", "Global"),
            ("Ctrl + B", "Toggle Primary Sidebar", "Global"),
            ("Ctrl + Shift + B", "Toggle Runbook Secondary Sidebar", "Nexus"),
            ("Ctrl + ,", "Toggle Settings", "Global"),
            ("F1 / Ctrl + /", "Keyboard Shortcuts", "Global"),
            ("Ctrl + Tab / Ctrl + PgDn", "Next Tab", "Nexus"),
            ("Ctrl + Shift + Tab / Ctrl + PgUp", "Previous Tab", "Nexus"),
            ("Ctrl + 1 .. 9", "Switch to Tab 1-9", "Nexus"),
            ("Ctrl + W / Ctrl + Shift + W", "Close Active Tab", "Nexus"),
            ("F6", "Toggle Pane Focus", "Nexus Split"),
            ("Ctrl + D", "Toggle Single / Dual Pane", "File Explorer"),
            ("Esc", "Close Active Dialog / Modal", "Global"),
        ];

        let mut list = div().flex().flex_col().gap(px(6.0)).p(px(14.0));
        for (keys, action, context) in shortcuts {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(rgb(palette.surface_secondary))
                    .border_1()
                    .border_color(rgb(palette.input_border_color))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .bg(rgb(palette.surface_color))
                                    .border_1()
                                    .border_color(rgb(palette.primary_color))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(palette.primary_color))
                                    .child(keys),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgb(palette.text_primary))
                                    .child(action),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgb(palette.text_muted))
                            .child(context),
                    ),
            );
        }

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(rgb(0x000000 & 0x77FFFFFF))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(540.0))
                    .rounded(px(6.0))
                    .bg(rgb(palette.surface_color))
                    .border_1()
                    .border_color(rgb(palette.primary_color))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(10.0))
                            .bg(rgb(palette.surface_secondary))
                            .border_b_1()
                            .border_color(rgb(palette.input_border_color))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(palette.text_primary))
                                    .child("Keyboard Shortcuts"),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .bg(rgb(palette.surface_color))
                                    .border_1()
                                    .border_color(rgb(palette.input_border_color))
                                    .text_size(px(11.0))
                                    .text_color(rgb(palette.error_color))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _win, cx| {
                                            this.state.show_keyboard_shortcuts_modal = false;
                                            cx.notify();
                                        }),
                                    )
                                    .child("Close ✕"),
                            ),
                    )
                    .child(list),
            )
    }
}
