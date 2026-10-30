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
        }
    }

    pub fn select_category(&mut self, category: PropertyCategory) {
        self.active_category = category;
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
    use crate::ui::widgets::fuzzy_searchable_dropdown::gpui_widget::render_fuzzy_dropdown_display;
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
                                m.active_category = category;
                            }
                            cx.notify();
                        }),
                    )
                    .child(cat.label()),
            );
        }

        let center_form = match modal.active_category {
            PropertyCategory::Connection => div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(form_field_label("Name:", &modal.draft.name, palette))
                .child(render_fuzzy_dropdown_display(&modal.protocol_dropdown, palette))
                .child(form_field_label("Host:", &modal.draft.host, palette))
                .child(form_field_label(
                    "Port Number:",
                    &modal.draft.port.to_string(),
                    palette,
                ))
                .child(form_field_label(
                    "Fallback Host (Optional):",
                    modal.draft.fallback_host.as_deref().unwrap_or(""),
                    palette,
                ))
                .child(form_field_label(
                    "Description:",
                    &modal.draft.description,
                    palette,
                ))
                .child(form_field_label(
                    "Reconnect Automatically:",
                    if modal.draft.auto_reconnect {
                        "☑ Reconnect automatically if connection is terminated"
                    } else {
                        "☐ Do not reconnect automatically"
                    },
                    palette,
                )),
            PropertyCategory::Authentication => div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(form_field_label("User Name:", &modal.draft.username, palette))
                .child(render_fuzzy_dropdown_display(
                    &modal.auth_method_dropdown,
                    palette,
                ))
                .child(form_field_label(
                    "Password:",
                    if modal.show_password {
                        &modal.draft.password
                    } else {
                        "••••••••"
                    },
                    palette,
                ))
                .child(form_field_label(
                    "Private Key File (Browse via rfd):",
                    modal.draft.private_key_path.as_deref().unwrap_or("(None)"),
                    palette,
                ))
                .child(form_field_label(
                    "Login Script:",
                    &modal.draft.login_script,
                    palette,
                )),
            PropertyCategory::SshTunneling => {
                let mut col = div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(render_fuzzy_dropdown_display(&modal.jump_mode_dropdown, palette));

                match modal.draft.jump_host_mode {
                    JumpHostMode::Direct => {}
                    JumpHostMode::ExistingSession => {
                        col = col.child(render_fuzzy_dropdown_display(
                            &modal.jump_session_dropdown,
                            palette,
                        ));
                    }
                    JumpHostMode::CustomJumpHost => {
                        col = col
                            .child(form_field_label(
                                "Jump Host IP / Hostname:",
                                modal.draft.custom_jump_host.as_deref().unwrap_or(""),
                                palette,
                            ))
                            .child(form_field_label(
                                "Jump Port:",
                                &modal.draft.custom_jump_port.to_string(),
                                palette,
                            ))
                            .child(form_field_label(
                                "Jump Username:",
                                modal.draft.custom_jump_username.as_deref().unwrap_or(""),
                                palette,
                            ));
                    }
                }

                col.child(render_fuzzy_dropdown_display(
                    &modal.tunnel_mode_dropdown,
                    palette,
                ))
            }
            PropertyCategory::TerminalAppearance => div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(render_fuzzy_dropdown_display(
                    &modal.color_scheme_dropdown,
                    palette,
                ))
                .child(render_fuzzy_dropdown_display(
                    &modal.font_size_dropdown,
                    palette,
                ))
                .child(form_field_label(
                    "Scrollback Buffer Lines:",
                    &modal.draft.scrollback_lines.to_string(),
                    palette,
                )),
            PropertyCategory::Logging => div().flex().flex_col().gap(px(8.0)).child(
                form_field_label(
                    "Automatic Session Logging:",
                    if modal.draft.enable_session_logging {
                        "☑ Enable automatic session logging on connect"
                    } else {
                        "☐ Disable automatic session logging"
                    },
                    palette,
                ),
            ),
        };

        let mut modal_box = div()
            .w(px(700.0))
            .h(px(500.0))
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
                    .child(div().flex_1().p(px(16.0)).child(center_form)),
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

    fn form_field_label(label: &'static str, value: &str, palette: AppPalette) -> gpui::Div {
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
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(rgb(palette.surface_secondary))
                    .border_1()
                    .border_color(rgb(palette.input_border_color))
                    .text_size(px(12.0))
                    .text_color(rgb(palette.text_primary))
                    .child(SharedString::from(value.to_string())),
            )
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
}
