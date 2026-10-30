use uuid::Uuid;

use crate::models::session_models::SessionProfile;
use crate::services::session_manager::{CircularJumpHostError, ResolvedSshRoute, SessionManager};

#[derive(Debug, Clone, PartialEq)]
pub struct ConnectedTerminalTab {
    pub tab_id: String,
    pub session_id: String,
    pub label: String,
    pub route: ResolvedSshRoute,
}

#[derive(Debug, Clone, Default)]
pub struct NexusPaneState {
    pub left_tabs: Vec<ConnectedTerminalTab>,
    pub active_left_index: usize,
    pub right_tabs: Vec<ConnectedTerminalTab>,
    pub active_right_index: usize,
    pub is_split_view: bool,
    pub broadcast_command: String,
}

impl NexusPaneState {
    pub fn open_session(
        &mut self,
        mgr: &SessionManager,
        session: &SessionProfile,
        to_right_pane: bool,
    ) -> Result<(), CircularJumpHostError> {
        let route = mgr.resolve_ssh_route(session)?;
        let tab = ConnectedTerminalTab {
            tab_id: format!("tab_{}", Uuid::new_v4().simple()),
            session_id: session.id.clone(),
            label: session.name.clone(),
            route,
        };

        if to_right_pane {
            self.is_split_view = true;
            self.right_tabs.push(tab);
            self.active_right_index = self.right_tabs.len() - 1;
        } else {
            self.left_tabs.push(tab);
            self.active_left_index = self.left_tabs.len() - 1;
        }

        Ok(())
    }

    pub fn close_left_tab(&mut self, index: usize) {
        if index < self.left_tabs.len() {
            self.left_tabs.remove(index);
            if self.active_left_index >= self.left_tabs.len() && !self.left_tabs.is_empty() {
                self.active_left_index = self.left_tabs.len() - 1;
            }
        }
    }

    pub fn close_right_tab(&mut self, index: usize) {
        if index < self.right_tabs.len() {
            self.right_tabs.remove(index);
            if self.active_right_index >= self.right_tabs.len() && !self.right_tabs.is_empty() {
                self.active_right_index = self.right_tabs.len() - 1;
            }
            if self.right_tabs.is_empty() {
                self.is_split_view = false;
            }
        }
    }

    pub fn active_left_tab(&self) -> Option<&ConnectedTerminalTab> {
        self.left_tabs.get(self.active_left_index)
    }

    pub fn active_right_tab(&self) -> Option<&ConnectedTerminalTab> {
        self.right_tabs.get(self.active_right_index)
    }
}

#[cfg(feature = "gui")]
pub mod gpui_view {
    use super::*;
    use crate::models::session_models::SessionProtocol;
    use crate::theme::app_theme::AppPalette;
    use gpui::prelude::*;
    use gpui::{div, px, rgb, FontWeight, SharedString};

    pub fn render_nexus_workspace(state: &NexusPaneState, palette: AppPalette) -> gpui::Div {
        let left_pane = render_terminal_pane(
            "Left Terminal Pane",
            &state.left_tabs,
            state.active_left_index,
            palette,
        );

        let mut split_row = div().flex_1().flex().gap(px(8.0)).child(left_pane);
        if state.is_split_view {
            split_row = split_row.child(render_terminal_pane(
                "Right Split Pane",
                &state.right_tabs,
                state.active_right_index,
                palette,
            ));
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .p(px(12.0))
            .gap(px(8.0))
            .bg(rgb(palette.background))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(4.0))
                    .bg(rgb(palette.surface_secondary))
                    .border_1()
                    .border_color(rgb(palette.input_border_color))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(palette.primary_color))
                            .child("⚡ Nexus Terminal Workspace"),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_color))
                            .child(if state.is_split_view {
                                "Split View: Active (Left + Right)"
                            } else {
                                "Single Pane View"
                            }),
                    ),
            )
            .child(split_row)
    }

    fn render_terminal_pane(
        pane_title: &'static str,
        tabs: &[ConnectedTerminalTab],
        active_idx: usize,
        palette: AppPalette,
    ) -> gpui::Div {
        let mut tab_bar = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(6.0))
            .bg(rgb(palette.surface_secondary))
            .border_b_1()
            .border_color(rgb(palette.input_border_color));

        if tabs.is_empty() {
            tab_bar = tab_bar.child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_muted))
                    .child(pane_title),
            );
        } else {
            for (i, tab) in tabs.iter().enumerate() {
                let is_active = i == active_idx;
                tab_bar = tab_bar.child(
                    div()
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(3.0))
                        .bg(rgb(if is_active {
                            palette.surface_color
                        } else {
                            palette.background
                        }))
                        .border_1()
                        .border_color(rgb(if is_active {
                            palette.primary_color
                        } else {
                            palette.input_border_color
                        }))
                        .text_size(px(11.0))
                        .text_color(rgb(if is_active {
                            palette.primary_color
                        } else {
                            palette.text_primary
                        }))
                        .child(SharedString::from(tab.label.clone())),
                );
            }
        }

        let body = if let Some(active) = tabs.get(active_idx) {
            let s = &active.route.target_session;
            let route_desc = if s.protocol == SessionProtocol::Local {
                "Local OS Shell (ConPTY / PTY ready for Phase 2)".to_string()
            } else if let Some(jh) = &active.route.jump_host {
                format!(
                    "SSH {}@{}:{} via Jump Host {}:{} ({:?})",
                    s.username, s.host, s.port, jh, active.route.jump_port, s.tunnel_mode
                )
            } else {
                format!("Direct SSH {}@{}:{}", s.username, s.host, s.port)
            };

            div()
                .flex_1()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(rgb(palette.text_primary))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(palette.success_color))
                        .child(SharedString::from(format!("Session: {}", active.label))),
                )
                .child(
                    div()
                        .text_color(rgb(palette.accent_color))
                        .child(SharedString::from(route_desc)),
                )
        } else {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(rgb(palette.text_muted))
                .child("No active session in this pane. Connect a session from the Sessions tab.")
        };

        div()
            .flex_1()
            .flex()
            .flex_col()
            .rounded(px(4.0))
            .bg(rgb(palette.surface_color))
            .border_1()
            .border_color(rgb(palette.input_border_color))
            .child(tab_bar)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::session_models::SessionProfile;
    use crate::services::session_manager::SessionManager;

    #[test]
    fn connecting_session_to_left_or_right_pane_resolves_route_and_activates_split() {
        let mut mgr = SessionManager::new_in_memory();
        let sess = mgr.create_session(SessionProfile::new_ssh("CORE_1", "10.10.1.1", 22, "admin"));
        let mut state = NexusPaneState::default();
        state.open_session(&mgr, &sess, false).unwrap();
        assert_eq!(state.left_tabs.len(), 1);
        assert!(!state.is_split_view);

        state.open_session(&mgr, &sess, true).unwrap();
        assert_eq!(state.right_tabs.len(), 1);
        assert!(state.is_split_view);
    }
}
