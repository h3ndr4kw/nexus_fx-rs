use crate::models::session_models::{AuthMethod, JumpHostMode, SessionProfile, SessionProtocol};
use crate::models::ssh_tunnel_models::TunnelMode;
use crate::services::session_manager::{SessionManager, SessionManagerError};
use crate::theme::app_theme::AppThemeType;
use crate::ui::widgets::fuzzy_searchable_dropdown::FuzzyDropdownState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PropertyCategory {
    #[default]
    Connection,
    Authentication,
    SshTunneling,
    TerminalAppearance,
    Logging,
}

impl PropertyCategory {
    pub const ALL: &'static [PropertyCategory] = &[
        PropertyCategory::Connection,
        PropertyCategory::Authentication,
        PropertyCategory::SshTunneling,
        PropertyCategory::TerminalAppearance,
        PropertyCategory::Logging,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Connection => "Connection",
            Self::Authentication => "  └ Authentication",
            Self::SshTunneling => "  └ SSH -> Tunneling",
            Self::TerminalAppearance => "Terminal -> Appearance",
            Self::Logging => "Logging",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertiesActiveField {
    Name,
    Host,
    Port,
    FallbackHost,
    Description,
    Username,
    Password,
    PrivateKey,
    LoginScript,
    CustomJumpHost,
    CustomJumpPort,
    CustomJumpUsername,
    ScrollbackLines,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertiesDropdownKind {
    Protocol,
    AuthMethod,
    JumpMode,
    JumpSession,
    TunnelMode,
    ColorScheme,
    FontSize,
}

#[derive(Debug, Clone)]
pub enum SessionPropertiesEvent {
    Saved {
        session: SessionProfile,
        connect_now: bool,
    },
    Cancelled,
}

pub struct SessionPropertiesModal {
    pub is_new: bool,
    pub draft: SessionProfile,
    pub active_category: PropertyCategory,
    pub show_password: bool,
    pub validation_error: Option<String>,
    pub focused_field: Option<PropertiesActiveField>,
    pub active_dropdown: Option<PropertiesDropdownKind>,
    pub protocol_dropdown: FuzzyDropdownState<SessionProtocol>,
    pub auth_method_dropdown: FuzzyDropdownState<AuthMethod>,
    pub jump_mode_dropdown: FuzzyDropdownState<JumpHostMode>,
    pub jump_session_dropdown: FuzzyDropdownState<(String, String)>,
    pub tunnel_mode_dropdown: FuzzyDropdownState<TunnelMode>,
    pub color_scheme_dropdown: FuzzyDropdownState<String>,
    pub font_size_dropdown: FuzzyDropdownState<u32>,
}

impl SessionPropertiesModal {
    pub fn new(initial: SessionProfile, mgr: &SessionManager) -> Self {
        let is_new = mgr.get_session(&initial.id).is_none();
        let available_jump_sessions: Vec<(String, String)> = mgr
            .sessions()
            .iter()
            .filter(|s| s.protocol == SessionProtocol::Ssh && s.id != initial.id)
            .map(|s| {
                let label = format!("{} ({}:{})", mgr.get_full_path_label(s), s.host, s.port);
                (s.id.clone(), label)
            })
            .collect();

        let selected_jump = initial.jump_session_id.as_ref().and_then(|jid| {
            available_jump_sessions
                .iter()
                .find(|(id, _)| id == jid)
                .cloned()
        });

        let mut scheme_options = vec!["Use Global Theme".to_string()];
        for theme in AppThemeType::ALL {
            scheme_options.push(theme.label().to_string());
        }
        let selected_scheme = initial
            .custom_theme_name
            .clone()
            .unwrap_or_else(|| "Use Global Theme".to_string());

        let font_sizes: Vec<u32> = (10..=24).collect();
        let selected_font_size = initial.custom_font_size.map(|f| f as u32).unwrap_or(14);

        Self {
            is_new,
            protocol_dropdown: FuzzyDropdownState::new(
                "prop_protocol",
                SessionProtocol::ALL.to_vec(),
                Some(initial.protocol),
                |p| p.label().to_string(),
                "Select Protocol",
            ),
            auth_method_dropdown: FuzzyDropdownState::new(
                "prop_auth_method",
                AuthMethod::ALL.to_vec(),
                Some(initial.auth_method),
                |a| a.label().to_string(),
                "Select Authentication Method",
            ),
            jump_mode_dropdown: FuzzyDropdownState::new(
                "prop_jump_mode",
                JumpHostMode::ALL.to_vec(),
                Some(initial.jump_host_mode),
                |m| m.label().to_string(),
                "Select Connection Mode",
            ),
            jump_session_dropdown: FuzzyDropdownState::new(
                "prop_jump_session",
                available_jump_sessions,
                selected_jump,
                |(_, label)| label.clone(),
                "Select Jump Host Session...",
            ),
            tunnel_mode_dropdown: FuzzyDropdownState::new(
                "prop_tunnel_mode",
                TunnelMode::ALL.to_vec(),
                Some(initial.tunnel_mode),
                |t| t.label().to_string(),
                "Select Tunnel Mode",
            ),
            color_scheme_dropdown: FuzzyDropdownState::new(
                "prop_color_scheme",
                scheme_options,
                Some(selected_scheme),
                |s| s.clone(),
                "Select Color Scheme",
            ),
            font_size_dropdown: FuzzyDropdownState::new(
                "prop_font_size",
                font_sizes,
                Some(selected_font_size),
                |sz| format!("{} pt", sz),
                "Select Font Size",
            ),
            draft: initial,
            active_category: PropertyCategory::Connection,
            show_password: false,
            validation_error: None,
            focused_field: Some(PropertiesActiveField::Name),
            active_dropdown: None,
        }
    }

    pub fn select_category(&mut self, category: PropertyCategory) {
        self.active_category = category;
        self.close_all_dropdowns();
        self.focused_field = match category {
            PropertyCategory::Connection => Some(PropertiesActiveField::Name),
            PropertyCategory::Authentication => Some(PropertiesActiveField::Username),
            PropertyCategory::SshTunneling => match self.draft.jump_host_mode {
                JumpHostMode::CustomJumpHost => Some(PropertiesActiveField::CustomJumpHost),
                _ => None,
            },
            PropertyCategory::TerminalAppearance => Some(PropertiesActiveField::ScrollbackLines),
            PropertyCategory::Logging => None,
        };
    }

    pub fn close_all_dropdowns(&mut self) {
        self.active_dropdown = None;
        self.protocol_dropdown.is_open = false;
        self.auth_method_dropdown.is_open = false;
        self.jump_mode_dropdown.is_open = false;
        self.jump_session_dropdown.is_open = false;
        self.tunnel_mode_dropdown.is_open = false;
        self.color_scheme_dropdown.is_open = false;
        self.font_size_dropdown.is_open = false;
    }

    pub fn focus_next_field(&mut self) {
        self.close_all_dropdowns();
        self.focused_field = match self.active_category {
            PropertyCategory::Connection => match self.focused_field {
                Some(PropertiesActiveField::Name) => Some(PropertiesActiveField::Host),
                Some(PropertiesActiveField::Host) => Some(PropertiesActiveField::Port),
                Some(PropertiesActiveField::Port) => Some(PropertiesActiveField::FallbackHost),
                Some(PropertiesActiveField::FallbackHost) => Some(PropertiesActiveField::Description),
                _ => Some(PropertiesActiveField::Name),
            },
            PropertyCategory::Authentication => match self.focused_field {
                Some(PropertiesActiveField::Username) => Some(PropertiesActiveField::Password),
                Some(PropertiesActiveField::Password) => Some(PropertiesActiveField::PrivateKey),
                Some(PropertiesActiveField::PrivateKey) => Some(PropertiesActiveField::LoginScript),
                _ => Some(PropertiesActiveField::Username),
            },
            PropertyCategory::SshTunneling => match self.focused_field {
                Some(PropertiesActiveField::CustomJumpHost) => Some(PropertiesActiveField::CustomJumpPort),
                Some(PropertiesActiveField::CustomJumpPort) => Some(PropertiesActiveField::CustomJumpUsername),
                _ => Some(PropertiesActiveField::CustomJumpHost),
            },
            PropertyCategory::TerminalAppearance => Some(PropertiesActiveField::ScrollbackLines),
            PropertyCategory::Logging => None,
        };
    }

    pub fn handle_char_input(&mut self, ch: char) {
        let Some(field) = self.focused_field else {
            return;
        };
        match field {
            PropertiesActiveField::Name => self.draft.name.push(ch),
            PropertiesActiveField::Host => self.draft.host.push(ch),
            PropertiesActiveField::Port => {
                if ch.is_ascii_digit() {
                    let mut s = if self.draft.port == 0 {
                        String::new()
                    } else {
                        self.draft.port.to_string()
                    };
                    s.push(ch);
                    if let Ok(p) = s.parse::<u16>() {
                        self.draft.port = p;
                    }
                }
            }
            PropertiesActiveField::FallbackHost => {
                let s = self.draft.fallback_host.get_or_insert_with(String::new);
                s.push(ch);
            }
            PropertiesActiveField::Description => self.draft.description.push(ch),
            PropertiesActiveField::Username => self.draft.username.push(ch),
            PropertiesActiveField::Password => self.draft.password.push(ch),
            PropertiesActiveField::PrivateKey => {
                let s = self.draft.private_key_path.get_or_insert_with(String::new);
                s.push(ch);
            }
            PropertiesActiveField::LoginScript => self.draft.login_script.push(ch),
            PropertiesActiveField::CustomJumpHost => {
                let s = self.draft.custom_jump_host.get_or_insert_with(String::new);
                s.push(ch);
            }
            PropertiesActiveField::CustomJumpPort => {
                if ch.is_ascii_digit() {
                    let mut s = if self.draft.custom_jump_port == 0 {
                        String::new()
                    } else {
                        self.draft.custom_jump_port.to_string()
                    };
                    s.push(ch);
                    if let Ok(p) = s.parse::<u16>() {
                        self.draft.custom_jump_port = p;
                    }
                }
            }
            PropertiesActiveField::CustomJumpUsername => {
                let s = self.draft.custom_jump_username.get_or_insert_with(String::new);
                s.push(ch);
            }
            PropertiesActiveField::ScrollbackLines => {
                if ch.is_ascii_digit() {
                    let mut s = if self.draft.scrollback_lines == 0 {
                        String::new()
                    } else {
                        self.draft.scrollback_lines.to_string()
                    };
                    s.push(ch);
                    if let Ok(lines) = s.parse::<u32>() {
                        self.draft.scrollback_lines = lines;
                    }
                }
            }
        }
    }

    pub fn handle_backspace(&mut self) {
        let Some(field) = self.focused_field else {
            return;
        };
        match field {
            PropertiesActiveField::Name => {
                self.draft.name.pop();
            }
            PropertiesActiveField::Host => {
                self.draft.host.pop();
            }
            PropertiesActiveField::Port => {
                let mut s = self.draft.port.to_string();
                s.pop();
                self.draft.port = s.parse::<u16>().unwrap_or(0);
            }
            PropertiesActiveField::FallbackHost => {
                if let Some(s) = &mut self.draft.fallback_host {
                    s.pop();
                    if s.is_empty() {
                        self.draft.fallback_host = None;
                    }
                }
            }
            PropertiesActiveField::Description => {
                self.draft.description.pop();
            }
            PropertiesActiveField::Username => {
                self.draft.username.pop();
            }
            PropertiesActiveField::Password => {
                self.draft.password.pop();
            }
            PropertiesActiveField::PrivateKey => {
                if let Some(s) = &mut self.draft.private_key_path {
                    s.pop();
                    if s.is_empty() {
                        self.draft.private_key_path = None;
                    }
                }
            }
            PropertiesActiveField::LoginScript => {
                self.draft.login_script.pop();
            }
            PropertiesActiveField::CustomJumpHost => {
                if let Some(s) = &mut self.draft.custom_jump_host {
                    s.pop();
                    if s.is_empty() {
                        self.draft.custom_jump_host = None;
                    }
                }
            }
            PropertiesActiveField::CustomJumpPort => {
                let mut s = self.draft.custom_jump_port.to_string();
                s.pop();
                self.draft.custom_jump_port = s.parse::<u16>().unwrap_or(0);
            }
            PropertiesActiveField::CustomJumpUsername => {
                if let Some(s) = &mut self.draft.custom_jump_username {
                    s.pop();
                    if s.is_empty() {
                        self.draft.custom_jump_username = None;
                    }
                }
            }
            PropertiesActiveField::ScrollbackLines => {
                let mut s = self.draft.scrollback_lines.to_string();
                s.pop();
                self.draft.scrollback_lines = s.parse::<u32>().unwrap_or(0);
            }
        }
    }

    #[cfg(feature = "gui")]
    pub fn handle_key_down(&mut self, ev: &gpui::KeyDownEvent) -> bool {
        let key = ev.keystroke.key.as_str();

        if let Some(kind) = self.active_dropdown {
            match key {
                "escape" => {
                    self.close_all_dropdowns();
                    return true;
                }
                "up" => {
                    match kind {
                        PropertiesDropdownKind::Protocol => self.protocol_dropdown.move_highlight_up(),
                        PropertiesDropdownKind::AuthMethod => self.auth_method_dropdown.move_highlight_up(),
                        PropertiesDropdownKind::JumpMode => self.jump_mode_dropdown.move_highlight_up(),
                        PropertiesDropdownKind::JumpSession => self.jump_session_dropdown.move_highlight_up(),
                        PropertiesDropdownKind::TunnelMode => self.tunnel_mode_dropdown.move_highlight_up(),
                        PropertiesDropdownKind::ColorScheme => self.color_scheme_dropdown.move_highlight_up(),
                        PropertiesDropdownKind::FontSize => self.font_size_dropdown.move_highlight_up(),
                    }
                    return true;
                }
                "down" => {
                    match kind {
                        PropertiesDropdownKind::Protocol => self.protocol_dropdown.move_highlight_down(),
                        PropertiesDropdownKind::AuthMethod => self.auth_method_dropdown.move_highlight_down(),
                        PropertiesDropdownKind::JumpMode => self.jump_mode_dropdown.move_highlight_down(),
                        PropertiesDropdownKind::JumpSession => self.jump_session_dropdown.move_highlight_down(),
                        PropertiesDropdownKind::TunnelMode => self.tunnel_mode_dropdown.move_highlight_down(),
                        PropertiesDropdownKind::ColorScheme => self.color_scheme_dropdown.move_highlight_down(),
                        PropertiesDropdownKind::FontSize => self.font_size_dropdown.move_highlight_down(),
                    }
                    return true;
                }
                "enter" => {
                    match kind {
                        PropertiesDropdownKind::Protocol => {
                            let _ = self.protocol_dropdown.select_highlighted();
                        }
                        PropertiesDropdownKind::AuthMethod => {
                            let _ = self.auth_method_dropdown.select_highlighted();
                        }
                        PropertiesDropdownKind::JumpMode => {
                            let _ = self.jump_mode_dropdown.select_highlighted();
                        }
                        PropertiesDropdownKind::JumpSession => {
                            let _ = self.jump_session_dropdown.select_highlighted();
                        }
                        PropertiesDropdownKind::TunnelMode => {
                            let _ = self.tunnel_mode_dropdown.select_highlighted();
                        }
                        PropertiesDropdownKind::ColorScheme => {
                            let _ = self.color_scheme_dropdown.select_highlighted();
                        }
                        PropertiesDropdownKind::FontSize => {
                            let _ = self.font_size_dropdown.select_highlighted();
                        }
                    }
                    self.sync_dropdowns_to_draft();
                    self.close_all_dropdowns();
                    return true;
                }
                _ => {}
            }
        }

        match key {
            "tab" => {
                self.focus_next_field();
                true
            }
            "backspace" => {
                self.handle_backspace();
                true
            }
            "space" => {
                self.handle_char_input(' ');
                true
            }
            _ => {
                if !ev.keystroke.modifiers.control
                    && !ev.keystroke.modifiers.alt
                    && !ev.keystroke.modifiers.platform
                {
                    if let Some(ch_str) = ev.keystroke.key_char.as_deref() {
                        for ch in ch_str.chars() {
                            self.handle_char_input(ch);
                        }
                        true
                    } else if key.len() == 1 {
                        let ch = key.chars().next().unwrap();
                        self.handle_char_input(ch);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
        }
    }

    pub fn sync_dropdowns_to_draft(&mut self) {
        if let Some(p) = self.protocol_dropdown.selected_item {
            self.draft.protocol = p;
        }
        if let Some(a) = self.auth_method_dropdown.selected_item {
            self.draft.auth_method = a;
        }
        if let Some(m) = self.jump_mode_dropdown.selected_item {
            self.draft.jump_host_mode = m;
        }
        if let Some((jid, _)) = &self.jump_session_dropdown.selected_item {
            self.draft.jump_session_id = Some(jid.clone());
        }
        if let Some(tm) = self.tunnel_mode_dropdown.selected_item {
            self.draft.tunnel_mode = tm;
        }
        if let Some(scheme) = &self.color_scheme_dropdown.selected_item {
            if scheme == "Use Global Theme" {
                self.draft.custom_theme_name = None;
            } else {
                self.draft.custom_theme_name = Some(scheme.clone());
            }
        }
        if let Some(sz) = self.font_size_dropdown.selected_item {
            self.draft.custom_font_size = Some(sz as f32);
        }
    }

    pub fn validate(&mut self, mgr: &SessionManager) -> Result<SessionProfile, SessionManagerError> {
        self.sync_dropdowns_to_draft();
        match mgr.validate_session(&self.draft) {
            Ok(()) => {
                self.validation_error = None;
                Ok(self.draft.clone())
            }
            Err(err) => {
                self.validation_error = Some(err.to_string());
                Err(err)
            }
        }
    }
}

#[cfg(feature = "gui")]
pub mod gpui_view {
    use super::*;
    use crate::theme::app_theme::AppPalette;
    use crate::ui::main_workspace::gpui_workspace::MainWorkspace;
    use gpui::prelude::*;
    use gpui::{div, px, rgb, Context, FontWeight, MouseButton, SharedString};

    pub fn render_session_properties_modal(
        modal: &SessionPropertiesModal,
        palette: AppPalette,
        cx: &mut Context<MainWorkspace>,
    ) -> gpui::Div {
        let mut left_tree = div()
            .w(px(180.0))
            .p(px(8.0))
            .bg(rgb(palette.surface_secondary))
            .border_r_1()
            .border_color(rgb(palette.input_border_color))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.text_muted))
                    .child("Category:"),
            );

        for cat in PropertyCategory::ALL {
            let is_active = modal.active_category == *cat;
            let category = *cat;
            left_tree = left_tree.child(
                div()
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(rgb(if is_active {
                        palette.surface_color
                    } else {
                        palette.surface_secondary
                    }))
                    .text_size(px(12.0))
                    .text_color(rgb(if is_active {
                        palette.primary_color
                    } else {
                        palette.text_primary
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _win, cx| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                m.select_category(category);
                            }
                            cx.notify();
                        }),
                    )
                    .child(cat.label()),
            );
        }

        let center_form = match modal.active_category {
            PropertyCategory::Connection => {
                let p_items: Vec<(String, bool)> = SessionProtocol::ALL
                    .iter()
                    .map(|p| (p.label().to_string(), modal.draft.protocol == *p))
                    .collect();

                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(editable_text_field(
                        "Name:",
                        &modal.draft.name,
                        PropertiesActiveField::Name,
                        modal.focused_field == Some(PropertiesActiveField::Name),
                        palette,
                        "e.g. Production Web Server",
                        cx,
                    ))
                    .child(render_dropdown_widget(
                        "Protocol:",
                        modal.draft.protocol.label().to_string(),
                        modal.active_dropdown == Some(PropertiesDropdownKind::Protocol),
                        p_items,
                        palette,
                        PropertiesDropdownKind::Protocol,
                        |this, idx| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                if let Some(&p) = SessionProtocol::ALL.get(idx) {
                                    m.protocol_dropdown.selected_item = Some(p);
                                    m.draft.protocol = p;
                                    if p == SessionProtocol::Ssh && m.draft.port == 0 {
                                        m.draft.port = 22;
                                    }
                                }
                            }
                        },
                        cx,
                    ))
                    .child(editable_text_field(
                        "Host:",
                        &modal.draft.host,
                        PropertiesActiveField::Host,
                        modal.focused_field == Some(PropertiesActiveField::Host),
                        palette,
                        "e.g. 192.168.1.100 or ssh.example.com",
                        cx,
                    ))
                    .child(editable_text_field(
                        "Port Number:",
                        &modal.draft.port.to_string(),
                        PropertiesActiveField::Port,
                        modal.focused_field == Some(PropertiesActiveField::Port),
                        palette,
                        "22",
                        cx,
                    ))
                    .child(editable_text_field(
                        "Fallback Host (Optional):",
                        modal.draft.fallback_host.as_deref().unwrap_or(""),
                        PropertiesActiveField::FallbackHost,
                        modal.focused_field == Some(PropertiesActiveField::FallbackHost),
                        palette,
                        "e.g. backup-ssh.example.com",
                        cx,
                    ))
                    .child(editable_text_field(
                        "Description:",
                        &modal.draft.description,
                        PropertiesActiveField::Description,
                        modal.focused_field == Some(PropertiesActiveField::Description),
                        palette,
                        "Optional description for this session",
                        cx,
                    ))
                    .child(render_checkbox(
                        "Reconnect Automatically:",
                        "Reconnect automatically if connection is terminated",
                        modal.draft.auto_reconnect,
                        palette,
                        |this| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                m.draft.auto_reconnect = !m.draft.auto_reconnect;
                            }
                        },
                        cx,
                    ))
            }
            PropertyCategory::Authentication => {
                let a_items: Vec<(String, bool)> = AuthMethod::ALL
                    .iter()
                    .map(|a| (a.label().to_string(), modal.draft.auth_method == *a))
                    .collect();

                let password_display = if modal.show_password {
                    modal.draft.password.clone()
                } else {
                    "•".repeat(modal.draft.password.len())
                };

                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(editable_text_field(
                        "User Name:",
                        &modal.draft.username,
                        PropertiesActiveField::Username,
                        modal.focused_field == Some(PropertiesActiveField::Username),
                        palette,
                        "e.g. root or admin",
                        cx,
                    ))
                    .child(render_dropdown_widget(
                        "Authentication Method:",
                        modal.draft.auth_method.label().to_string(),
                        modal.active_dropdown == Some(PropertiesDropdownKind::AuthMethod),
                        a_items,
                        palette,
                        PropertiesDropdownKind::AuthMethod,
                        |this, idx| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                if let Some(&a) = AuthMethod::ALL.get(idx) {
                                    m.auth_method_dropdown.selected_item = Some(a);
                                    m.draft.auth_method = a;
                                }
                            }
                        },
                        cx,
                    ))
                    .child(editable_text_field(
                        "Password:",
                        &password_display,
                        PropertiesActiveField::Password,
                        modal.focused_field == Some(PropertiesActiveField::Password),
                        palette,
                        "Enter password...",
                        cx,
                    ))
                    .child(render_checkbox(
                        "Show Password:",
                        "Reveal password characters in plain text",
                        modal.show_password,
                        palette,
                        |this| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                m.show_password = !m.show_password;
                            }
                        },
                        cx,
                    ))
                    .child(render_private_key_picker(
                        modal.draft.private_key_path.as_deref().unwrap_or(""),
                        modal.focused_field == Some(PropertiesActiveField::PrivateKey),
                        palette,
                        cx,
                    ))
                    .child(editable_text_field(
                        "Login Script:",
                        &modal.draft.login_script,
                        PropertiesActiveField::LoginScript,
                        modal.focused_field == Some(PropertiesActiveField::LoginScript),
                        palette,
                        "Optional command executed upon login",
                        cx,
                    ))
            }
            PropertyCategory::SshTunneling => {
                let jm_items: Vec<(String, bool)> = JumpHostMode::ALL
                    .iter()
                    .map(|m| (m.label().to_string(), modal.draft.jump_host_mode == *m))
                    .collect();

                let mut col = div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(render_dropdown_widget(
                        "Connection Mode / Jump Host:",
                        modal.draft.jump_host_mode.label().to_string(),
                        modal.active_dropdown == Some(PropertiesDropdownKind::JumpMode),
                        jm_items,
                        palette,
                        PropertiesDropdownKind::JumpMode,
                        |this, idx| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                if let Some(&jm) = JumpHostMode::ALL.get(idx) {
                                    m.jump_mode_dropdown.selected_item = Some(jm);
                                    m.draft.jump_host_mode = jm;
                                }
                            }
                        },
                        cx,
                    ));

                match modal.draft.jump_host_mode {
                    JumpHostMode::Direct => {}
                    JumpHostMode::ExistingSession => {
                        let js_items: Vec<(String, bool)> = modal
                            .jump_session_dropdown
                            .items
                            .iter()
                            .map(|(id, lbl)| {
                                (
                                    lbl.clone(),
                                    modal.draft.jump_session_id.as_deref() == Some(id.as_str()),
                                )
                            })
                            .collect();

                        let current_js_label = modal
                            .jump_session_dropdown
                            .selected_item
                            .as_ref()
                            .map(|(_, l)| l.clone())
                            .unwrap_or_else(|| "Select Jump Host Session...".to_string());

                        col = col.child(render_dropdown_widget(
                            "Select Jump Session:",
                            current_js_label,
                            modal.active_dropdown == Some(PropertiesDropdownKind::JumpSession),
                            js_items,
                            palette,
                            PropertiesDropdownKind::JumpSession,
                            |this, idx| {
                                if let Some(m) = &mut this.state.active_properties_modal {
                                    if let Some((id, lbl)) =
                                        m.jump_session_dropdown.items.get(idx).cloned()
                                    {
                                        m.jump_session_dropdown.selected_item =
                                            Some((id.clone(), lbl));
                                        m.draft.jump_session_id = Some(id);
                                    }
                                }
                            },
                            cx,
                        ));
                    }
                    JumpHostMode::CustomJumpHost => {
                        col = col
                            .child(editable_text_field(
                                "Jump Host IP / Hostname:",
                                modal.draft.custom_jump_host.as_deref().unwrap_or(""),
                                PropertiesActiveField::CustomJumpHost,
                                modal.focused_field == Some(PropertiesActiveField::CustomJumpHost),
                                palette,
                                "e.g. 10.0.0.1",
                                cx,
                            ))
                            .child(editable_text_field(
                                "Jump Port:",
                                &modal.draft.custom_jump_port.to_string(),
                                PropertiesActiveField::CustomJumpPort,
                                modal.focused_field == Some(PropertiesActiveField::CustomJumpPort),
                                palette,
                                "22",
                                cx,
                            ))
                            .child(editable_text_field(
                                "Jump Username:",
                                modal.draft.custom_jump_username.as_deref().unwrap_or(""),
                                PropertiesActiveField::CustomJumpUsername,
                                modal.focused_field == Some(PropertiesActiveField::CustomJumpUsername),
                                palette,
                                "e.g. jumpuser",
                                cx,
                            ));
                    }
                }

                let tm_items: Vec<(String, bool)> = TunnelMode::ALL
                    .iter()
                    .map(|tm| (tm.label().to_string(), modal.draft.tunnel_mode == *tm))
                    .collect();

                col.child(render_dropdown_widget(
                    "SSH Tunneling Mode:",
                    modal.draft.tunnel_mode.label().to_string(),
                    modal.active_dropdown == Some(PropertiesDropdownKind::TunnelMode),
                    tm_items,
                    palette,
                    PropertiesDropdownKind::TunnelMode,
                    |this, idx| {
                        if let Some(m) = &mut this.state.active_properties_modal {
                            if let Some(&tm) = TunnelMode::ALL.get(idx) {
                                m.tunnel_mode_dropdown.selected_item = Some(tm);
                                m.draft.tunnel_mode = tm;
                            }
                        }
                    },
                    cx,
                ))
            }
            PropertyCategory::TerminalAppearance => {
                let cs_items: Vec<(String, bool)> = modal
                    .color_scheme_dropdown
                    .items
                    .iter()
                    .map(|scheme| {
                        let is_sel = modal.draft.custom_theme_name.as_deref() == Some(scheme.as_str())
                            || (scheme == "Use Global Theme"
                                && modal.draft.custom_theme_name.is_none());
                        (scheme.clone(), is_sel)
                    })
                    .collect();

                let current_cs = modal
                    .draft
                    .custom_theme_name
                    .clone()
                    .unwrap_or_else(|| "Use Global Theme".to_string());

                let fs_items: Vec<(String, bool)> = modal
                    .font_size_dropdown
                    .items
                    .iter()
                    .map(|sz| {
                        let is_sel = modal.draft.custom_font_size == Some(*sz as f32)
                            || (modal.draft.custom_font_size.is_none() && *sz == 14);
                        (format!("{} pt", sz), is_sel)
                    })
                    .collect();

                let current_fs = format!(
                    "{} pt",
                    modal.draft.custom_font_size.map(|f| f as u32).unwrap_or(14)
                );

                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(render_dropdown_widget(
                        "Terminal Color Scheme:",
                        current_cs,
                        modal.active_dropdown == Some(PropertiesDropdownKind::ColorScheme),
                        cs_items,
                        palette,
                        PropertiesDropdownKind::ColorScheme,
                        |this, idx| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                if let Some(scheme) = m.color_scheme_dropdown.items.get(idx).cloned() {
                                    m.color_scheme_dropdown.selected_item = Some(scheme.clone());
                                    if scheme == "Use Global Theme" {
                                        m.draft.custom_theme_name = None;
                                    } else {
                                        m.draft.custom_theme_name = Some(scheme);
                                    }
                                }
                            }
                        },
                        cx,
                    ))
                    .child(render_dropdown_widget(
                        "Terminal Font Size:",
                        current_fs,
                        modal.active_dropdown == Some(PropertiesDropdownKind::FontSize),
                        fs_items,
                        palette,
                        PropertiesDropdownKind::FontSize,
                        |this, idx| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                if let Some(&sz) = m.font_size_dropdown.items.get(idx) {
                                    m.font_size_dropdown.selected_item = Some(sz);
                                    m.draft.custom_font_size = Some(sz as f32);
                                }
                            }
                        },
                        cx,
                    ))
                    .child(editable_text_field(
                        "Scrollback Buffer Lines:",
                        &modal.draft.scrollback_lines.to_string(),
                        PropertiesActiveField::ScrollbackLines,
                        modal.focused_field == Some(PropertiesActiveField::ScrollbackLines),
                        palette,
                        "10000",
                        cx,
                    ))
            }
            PropertyCategory::Logging => div().flex().flex_col().gap(px(8.0)).child(
                render_checkbox(
                    "Automatic Session Logging:",
                    "Enable automatic session logging on connect",
                    modal.draft.enable_session_logging,
                    palette,
                    |this| {
                        if let Some(m) = &mut this.state.active_properties_modal {
                            m.draft.enable_session_logging = !m.draft.enable_session_logging;
                        }
                    },
                    cx,
                ),
            ),
        };

        let mut modal_box = div()
            .w(px(720.0))
            .h(px(520.0))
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
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.text_primary))
                    .child(SharedString::from(format!(
                        "Properties of {}",
                        modal.draft.name
                    ))),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .child(left_tree)
                    .child(
                        div()
                            .flex_1()
                            .p(px(16.0))
                            .child(center_form),
                    ),
            );

        if let Some(err_msg) = &modal.validation_error {
            modal_box = modal_box.child(
                div()
                    .px(px(14.0))
                    .py(px(6.0))
                    .bg(rgb(palette.surface_secondary))
                    .border_t_1()
                    .border_color(rgb(palette.error_color))
                    .text_size(px(11.0))
                    .text_color(rgb(palette.error_color))
                    .child(SharedString::from(format!("⚠ {}", err_msg))),
            );
        }

        modal_box.child(
            div()
                .px(px(14.0))
                .py(px(10.0))
                .bg(rgb(palette.surface_secondary))
                .border_t_1()
                .border_color(rgb(palette.input_border_color))
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(rgb(palette.surface_color))
                        .border_1()
                        .border_color(rgb(palette.input_border_color))
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text_primary))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _win, cx| {
                                let _ = this.state.confirm_properties_modal(false);
                                cx.notify();
                            }),
                        )
                        .child("OK"),
                )
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(rgb(palette.primary_color))
                        .border_1()
                        .border_color(rgb(palette.input_border_color))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0x1E1E1E))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _win, cx| {
                                let _ = this.state.confirm_properties_modal(true);
                                cx.notify();
                            }),
                        )
                        .child("Connect"),
                )
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(rgb(palette.error_color))
                        .border_1()
                        .border_color(rgb(palette.input_border_color))
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text_primary))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.cancel_properties_modal();
                                cx.notify();
                            }),
                        )
                        .child("Cancel"),
                ),
        )
    }

    fn editable_text_field(
        label: &'static str,
        value: &str,
        field: PropertiesActiveField,
        is_focused: bool,
        palette: AppPalette,
        placeholder: &'static str,
        cx: &mut Context<MainWorkspace>,
    ) -> gpui::Div {
        let display_text = if is_focused {
            if value.is_empty() {
                "│".to_string()
            } else {
                format!("{}│", value)
            }
        } else if value.is_empty() {
            placeholder.to_string()
        } else {
            value.to_string()
        };

        let is_placeholder = !is_focused && value.is_empty();

        div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_color))
                    .child(label),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .cursor_text()
                    .bg(rgb(if is_focused {
                        palette.surface_color
                    } else {
                        palette.surface_secondary
                    }))
                    .border_1()
                    .border_color(rgb(if is_focused {
                        palette.primary_color
                    } else {
                        palette.input_border_color
                    }))
                    .text_size(px(12.0))
                    .text_color(rgb(if is_placeholder {
                        palette.text_muted
                    } else {
                        palette.text_primary
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _win, cx| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                m.close_all_dropdowns();
                                m.focused_field = Some(field);
                            }
                            cx.notify();
                        }),
                    )
                    .child(SharedString::from(display_text)),
            )
    }

    fn render_private_key_picker(
        path: &str,
        is_focused: bool,
        palette: AppPalette,
        cx: &mut Context<MainWorkspace>,
    ) -> gpui::Div {
        let display_text = if is_focused {
            if path.is_empty() {
                "│".to_string()
            } else {
                format!("{}│", path)
            }
        } else if path.is_empty() {
            "Browse private key file or type path...".to_string()
        } else {
            path.to_string()
        };

        let is_placeholder = !is_focused && path.is_empty();

        div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_color))
                    .child("Private Key File:"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .cursor_text()
                            .bg(rgb(if is_focused {
                                palette.surface_color
                            } else {
                                palette.surface_secondary
                            }))
                            .border_1()
                            .border_color(rgb(if is_focused {
                                palette.primary_color
                            } else {
                                palette.input_border_color
                            }))
                            .text_size(px(12.0))
                            .text_color(rgb(if is_placeholder {
                                palette.text_muted
                            } else {
                                palette.text_primary
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _win, cx| {
                                    if let Some(m) = &mut this.state.active_properties_modal {
                                        m.close_all_dropdowns();
                                        m.focused_field = Some(PropertiesActiveField::PrivateKey);
                                    }
                                    cx.notify();
                                }),
                            )
                            .child(SharedString::from(display_text)),
                    )
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .bg(rgb(palette.surface_color))
                            .border_1()
                            .border_color(rgb(palette.primary_color))
                            .text_size(px(11.0))
                            .text_color(rgb(palette.primary_color))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _win, cx| {
                                    if let Some(file_path) = rfd::FileDialog::new().pick_file() {
                                        if let Some(m) = &mut this.state.active_properties_modal {
                                            m.draft.private_key_path =
                                                Some(file_path.to_string_lossy().to_string());
                                        }
                                        cx.notify();
                                    }
                                }),
                            )
                            .child("Browse..."),
                    ),
            )
    }

    fn render_checkbox(
        label_title: &'static str,
        checkbox_text: &'static str,
        is_checked: bool,
        palette: AppPalette,
        on_toggle: impl Fn(&mut MainWorkspace) + 'static + Send + Sync,
        cx: &mut Context<MainWorkspace>,
    ) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_color))
                    .child(label_title),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _win, cx| {
                            on_toggle(this);
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(rgb(palette.primary_color))
                            .bg(rgb(if is_checked {
                                palette.primary_color
                            } else {
                                palette.surface_color
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0x1E1E1E))
                            .child(if is_checked { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_primary))
                            .child(checkbox_text),
                    ),
            )
    }

    fn render_dropdown_widget(
        label_title: &'static str,
        selected_label: String,
        is_open: bool,
        items: Vec<(String, bool)>,
        palette: AppPalette,
        toggle_kind: PropertiesDropdownKind,
        on_select: impl Fn(&mut MainWorkspace, usize) + 'static + Clone + Send + Sync,
        cx: &mut Context<MainWorkspace>,
    ) -> gpui::Div {
        let mut widget = div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_color))
                    .child(label_title),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(rgb(palette.surface_secondary))
                    .border_1()
                    .border_color(rgb(if is_open {
                        palette.primary_color
                    } else {
                        palette.input_border_color
                    }))
                    .text_size(px(12.0))
                    .text_color(rgb(palette.text_primary))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _win, cx| {
                            if let Some(m) = &mut this.state.active_properties_modal {
                                let will_open = m.active_dropdown != Some(toggle_kind);
                                m.close_all_dropdowns();
                                if will_open {
                                    m.active_dropdown = Some(toggle_kind);
                                    m.focused_field = None;
                                }
                            }
                            cx.notify();
                        }),
                    )
                    .child(SharedString::from(selected_label))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgb(palette.text_color))
                            .child(if is_open { "▲" } else { "▼" }),
                    ),
            );

        if is_open {
            let mut list_box = div()
                .mt(px(2.0))
                .p(px(4.0))
                .rounded(px(4.0))
                .bg(rgb(palette.surface_color))
                .border_1()
                .border_color(rgb(palette.primary_color))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .max_h(px(160.0))
                .overflow_hidden();

            for (idx, (item_label, is_selected)) in items.into_iter().enumerate() {
                let handler = on_select.clone();
                list_box = list_box.child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(rgb(if is_selected {
                            palette.surface_secondary
                        } else {
                            palette.surface_color
                        }))
                        .text_size(px(12.0))
                        .font_weight(if is_selected {
                            FontWeight::BOLD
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
                                handler(this, idx);
                                if let Some(m) = &mut this.state.active_properties_modal {
                                    m.close_all_dropdowns();
                                }
                                cx.notify();
                            }),
                        )
                        .child(SharedString::from(item_label)),
                );
            }

            widget = widget.child(list_box);
        }

        widget
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_modal_validates_empty_ssh_host_and_populates_jump_dropdown() {
        let mut mgr = SessionManager::new_in_memory();
        let jump = mgr.create_session(SessionProfile::new_ssh("OAM_JUMP", "10.0.0.1", 22, "root"));
        let invalid_ssh = SessionProfile::new_ssh("BROKEN", "", 22, "admin");
        let mut modal = SessionPropertiesModal::new(invalid_ssh, &mgr);

        assert_eq!(modal.jump_session_dropdown.items.len(), 1);
        assert_eq!(modal.jump_session_dropdown.items[0].0, jump.id);
        assert!(modal.validate(&mgr).is_err());
        assert!(modal.validation_error.is_some());
    }

    #[test]
    fn properties_modal_includes_appearance_fuzzy_dropdowns_and_syncs_selections() {
        let mgr = SessionManager::new_in_memory();
        let ssh = SessionProfile::new_ssh("NODE_1", "10.0.0.5", 22, "admin");
        let mut modal = SessionPropertiesModal::new(ssh, &mgr);

        assert!(!modal.color_scheme_dropdown.items.is_empty());
        assert!(!modal.font_size_dropdown.items.is_empty());
        modal.select_category(PropertyCategory::TerminalAppearance);
        assert_eq!(modal.active_category, PropertyCategory::TerminalAppearance);

        modal.color_scheme_dropdown.selected_item = Some("Tokyo Night".to_string());
        modal.font_size_dropdown.selected_item = Some(16);
        modal.sync_dropdowns_to_draft();
        assert_eq!(modal.draft.custom_theme_name.as_deref(), Some("Tokyo Night"));
        assert_eq!(modal.draft.custom_font_size, Some(16.0));
    }

    #[test]
    fn properties_modal_handles_char_input_and_backspace() {
        let mgr = SessionManager::new_in_memory();
        let ssh = SessionProfile::new_ssh("ORIGINAL", "10.0.0.1", 22, "admin");
        let mut modal = SessionPropertiesModal::new(ssh, &mgr);

        modal.focused_field = Some(PropertiesActiveField::Name);
        modal.handle_char_input('_');
        modal.handle_char_input('2');
        assert_eq!(modal.draft.name, "ORIGINAL_2");

        modal.handle_backspace();
        assert_eq!(modal.draft.name, "ORIGINAL_");

        modal.focused_field = Some(PropertiesActiveField::Port);
        modal.draft.port = 22;
        modal.handle_char_input('2');
        assert_eq!(modal.draft.port, 222);

        modal.handle_backspace();
        assert_eq!(modal.draft.port, 22);

        modal.focus_next_field();
        assert_eq!(modal.focused_field, Some(PropertiesActiveField::FallbackHost));
    }
}
