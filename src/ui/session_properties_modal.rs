use crate::models::session_models::{AuthMethod, JumpHostMode, SessionProfile, SessionProtocol};
use crate::models::ssh_tunnel_models::TunnelMode;
use crate::services::session_manager::{SessionManager, SessionManagerError};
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
    pub draft: SessionProfile,
    pub active_category: PropertyCategory,
    pub show_password: bool,
    pub validation_error: Option<String>,
    pub protocol_dropdown: FuzzyDropdownState<SessionProtocol>,
    pub auth_method_dropdown: FuzzyDropdownState<AuthMethod>,
    pub jump_mode_dropdown: FuzzyDropdownState<JumpHostMode>,
    pub jump_session_dropdown: FuzzyDropdownState<(String, String)>,
    pub tunnel_mode_dropdown: FuzzyDropdownState<TunnelMode>,
}

impl SessionPropertiesModal {
    pub fn new(initial: SessionProfile, mgr: &SessionManager) -> Self {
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

        Self {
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
            draft: initial,
            active_category: PropertyCategory::Connection,
            show_password: false,
            validation_error: None,
        }
    }

    pub fn validate(&mut self, mgr: &SessionManager) -> Result<SessionProfile, SessionManagerError> {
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
    use crate::ui::widgets::fuzzy_searchable_dropdown::gpui_widget::render_fuzzy_dropdown_display;
    use gpui::prelude::*;
    use gpui::{div, px, rgb, FontWeight, SharedString};

    pub fn render_session_properties_modal(
        modal: &SessionPropertiesModal,
        palette: AppPalette,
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
                    .child(cat.label()),
            );
        }

        let center_form = match modal.active_category {
            PropertyCategory::Connection => div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(form_field_label("Name:", &modal.draft.name, palette))
                .child(render_fuzzy_dropdown_display(&modal.protocol_dropdown, palette))
                .child(form_field_label("Host:", &modal.draft.host, palette))
                .child(form_field_label(
                    "Port Number:",
                    &modal.draft.port.to_string(),
                    palette,
                ))
                .child(form_field_label(
                    "Description:",
                    &modal.draft.description,
                    palette,
                )),
            PropertyCategory::Authentication => div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(form_field_label("User Name:", &modal.draft.username, palette))
                .child(render_fuzzy_dropdown_display(
                    &modal.auth_method_dropdown,
                    palette,
                )),
            PropertyCategory::SshTunneling => div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(render_fuzzy_dropdown_display(&modal.jump_mode_dropdown, palette))
                .child(render_fuzzy_dropdown_display(
                    &modal.jump_session_dropdown,
                    palette,
                ))
                .child(render_fuzzy_dropdown_display(
                    &modal.tunnel_mode_dropdown,
                    palette,
                )),
            PropertyCategory::TerminalAppearance => div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(form_field_label(
                    "Scrollback Buffer Lines:",
                    &modal.draft.scrollback_lines.to_string(),
                    palette,
                )),
            PropertyCategory::Logging => div().flex().flex_col().gap(px(10.0)).child(
                form_field_label(
                    "Automatic Session Logging:",
                    if modal.draft.enable_session_logging {
                        "Enabled"
                    } else {
                        "Disabled"
                    },
                    palette,
                ),
            ),
        };

        div()
            .w(px(680.0))
            .h(px(460.0))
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
            )
    }

    fn form_field_label(label: &'static str, value: &str, palette: AppPalette) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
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
}
