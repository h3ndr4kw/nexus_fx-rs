use uuid::Uuid;

use crate::models::session_models::SessionProfile;
use crate::services::session_manager::{CircularJumpHostError, ResolvedSshRoute, SessionManager};
use crate::services::ssh_log_service::SshLogService;
use crate::services::ssh_tunnel_manager::SshTunnelManager;
use crate::services::terminal_session::{TerminalBuffer, TerminalSessionHandle};
use crate::ui::interactive_runbook_sidebar::{
    InteractiveRunbookSidebarState, SYNCED_TARGET_LABEL,
};
use crate::ui::widgets::fuzzy_searchable_dropdown::FuzzyDropdownState;

pub const MAX_COMMAND_HISTORY: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BroadcastTarget {
    AllConnectedSessions,
    ActiveLeftAndRightSplitPanes,
    SingleTab { tab_id: String, label: String },
}

impl BroadcastTarget {
    pub fn label(&self) -> String {
        match self {
            Self::AllConnectedSessions => "All Connected Sessions".to_string(),
            Self::ActiveLeftAndRightSplitPanes => "Active Left & Right Split Panes".to_string(),
            Self::SingleTab { label, .. } => format!("Tab: {}", label),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConnectedTerminalTab {
    pub tab_id: String,
    pub session_id: String,
    pub label: String,
    pub route: ResolvedSshRoute,
    pub terminal: TerminalSessionHandle,
    pub tunnel_lease_id: Option<String>,
}

pub struct NexusPaneState {
    pub left_tabs: Vec<ConnectedTerminalTab>,
    pub active_left_index: usize,
    pub right_tabs: Vec<ConnectedTerminalTab>,
    pub active_right_index: usize,
    pub is_split_view: bool,
    pub broadcast_command: String,
    pub broadcast_target_dropdown: FuzzyDropdownState<BroadcastTarget>,
    pub command_history: Vec<String>,
    pub history_cursor: Option<usize>,
    pub draft_before_history: String,
    pub tunnel_manager: SshTunnelManager,
    pub log_service: SshLogService,
    pub global_ssh_logging_enabled: bool,
    pub runbook_sidebar: InteractiveRunbookSidebarState,
}

impl Default for NexusPaneState {
    fn default() -> Self {
        let default_targets = vec![
            BroadcastTarget::AllConnectedSessions,
            BroadcastTarget::ActiveLeftAndRightSplitPanes,
        ];
        Self {
            left_tabs: Vec::new(),
            active_left_index: 0,
            right_tabs: Vec::new(),
            active_right_index: 0,
            is_split_view: false,
            broadcast_command: String::new(),
            broadcast_target_dropdown: FuzzyDropdownState::new(
                "nexus_broadcast_target",
                default_targets,
                Some(BroadcastTarget::AllConnectedSessions),
                |t| t.label(),
                "Select Broadcast Target",
            ),
            command_history: Vec::new(),
            history_cursor: None,
            draft_before_history: String::new(),
            tunnel_manager: SshTunnelManager::new(),
            log_service: SshLogService::default(),
            global_ssh_logging_enabled: false,
            runbook_sidebar: InteractiveRunbookSidebarState::default(),
        }
    }
}

impl NexusPaneState {
    pub fn open_session(
        &mut self,
        mgr: &SessionManager,
        session: &SessionProfile,
        to_right_pane: bool,
    ) -> Result<(), CircularJumpHostError> {
        let route = mgr.resolve_ssh_route(session)?;
        let lease = self.tunnel_manager.acquire_lease(&route);
        let lease_id = lease.as_ref().map(|l| l.lease_id.clone());

        let log_enabled = self.global_ssh_logging_enabled || session.enable_session_logging;
        let logger = self
            .log_service
            .start_session_log(
                log_enabled,
                &session.name,
                &session.host,
                session.port,
                route.jump_host.as_deref(),
            )
            .ok()
            .flatten();

        let buffer = TerminalBuffer::from_route(&route, 24, 80, logger, lease);
        let tab = ConnectedTerminalTab {
            tab_id: format!("tab_{}", Uuid::new_v4().simple()),
            session_id: session.id.clone(),
            label: session.name.clone(),
            route,
            terminal: TerminalSessionHandle::new(buffer),
            tunnel_lease_id: lease_id,
        };

        if to_right_pane {
            self.is_split_view = true;
            self.right_tabs.push(tab);
            self.active_right_index = self.right_tabs.len() - 1;
        } else {
            self.left_tabs.push(tab);
            self.active_left_index = self.left_tabs.len() - 1;
        }

        self.refresh_broadcast_targets();
        Ok(())
    }

    pub fn close_left_tab(&mut self, index: usize) {
        if index < self.left_tabs.len() {
            let removed = self.left_tabs.remove(index);
            if let Some(lease_id) = &removed.tunnel_lease_id {
                self.tunnel_manager.release_lease(lease_id);
            }
            if self.active_left_index >= self.left_tabs.len() && !self.left_tabs.is_empty() {
                self.active_left_index = self.left_tabs.len() - 1;
            }
            self.refresh_broadcast_targets();
        }
    }

    pub fn close_right_tab(&mut self, index: usize) {
        if index < self.right_tabs.len() {
            let removed = self.right_tabs.remove(index);
            if let Some(lease_id) = &removed.tunnel_lease_id {
                self.tunnel_manager.release_lease(lease_id);
            }
            if self.active_right_index >= self.right_tabs.len() && !self.right_tabs.is_empty() {
                self.active_right_index = self.right_tabs.len() - 1;
            }
            if self.right_tabs.is_empty() {
                self.is_split_view = false;
            }
            self.refresh_broadcast_targets();
        }
    }

    pub fn refresh_broadcast_targets(&mut self) {
        let mut items = vec![
            BroadcastTarget::AllConnectedSessions,
            BroadcastTarget::ActiveLeftAndRightSplitPanes,
        ];
        for tab in self.left_tabs.iter().chain(self.right_tabs.iter()) {
            items.push(BroadcastTarget::SingleTab {
                tab_id: tab.tab_id.clone(),
                label: tab.label.clone(),
            });
        }

        let current_sel = self
            .broadcast_target_dropdown
            .selected_item
            .clone()
            .filter(|sel| items.contains(sel))
            .unwrap_or(BroadcastTarget::AllConnectedSessions);

        let target_labels: Vec<String> = items.iter().map(|t| t.label()).collect();
        self.broadcast_target_dropdown.items = items;
        self.broadcast_target_dropdown.selected_item = Some(current_sel);
        self.runbook_sidebar.sync_available_targets(&target_labels);
    }

    pub fn resolve_recipients_for_target(&self, target: &BroadcastTarget) -> Vec<TerminalSessionHandle> {
        let mut recipients: Vec<TerminalSessionHandle> = Vec::new();
        match target {
            BroadcastTarget::AllConnectedSessions => {
                for tab in self.left_tabs.iter().chain(self.right_tabs.iter()) {
                    recipients.push(tab.terminal.clone());
                }
            }
            BroadcastTarget::ActiveLeftAndRightSplitPanes => {
                if let Some(left) = self.active_left_tab() {
                    recipients.push(left.terminal.clone());
                }
                if self.is_split_view
                    && let Some(right) = self.active_right_tab()
                {
                    recipients.push(right.terminal.clone());
                }
            }
            BroadcastTarget::SingleTab { tab_id, .. } => {
                for tab in self.left_tabs.iter().chain(self.right_tabs.iter()) {
                    if &tab.tab_id == tab_id {
                        recipients.push(tab.terminal.clone());
                        break;
                    }
                }
            }
        }
        recipients
    }

    pub fn execute_notebook_script_cell(
        &mut self,
        block_id: &str,
        selection_range: Option<(usize, usize)>,
    ) -> usize {
        let Some(doc) = self.runbook_sidebar.active_document() else {
            return 0;
        };
        let Some(block) = doc.blocks.iter().find(|b| b.id == block_id) else {
            return 0;
        };
        let lines = block.lines_to_execute(selection_range);
        if lines.is_empty() {
            return 0;
        }

        let override_label = block
            .target_node_override
            .clone()
            .unwrap_or_else(|| SYNCED_TARGET_LABEL.to_string());

        let resolved_target = if override_label == SYNCED_TARGET_LABEL {
            self.broadcast_target_dropdown
                .selected_item
                .clone()
                .unwrap_or(BroadcastTarget::AllConnectedSessions)
        } else {
            self.broadcast_target_dropdown
                .items
                .iter()
                .find(|t| t.label() == override_label)
                .cloned()
                .unwrap_or(BroadcastTarget::AllConnectedSessions)
        };

        let target_label = resolved_target.label();
        let recipients = self.resolve_recipients_for_target(&resolved_target);

        for line in &lines {
            for handle in &recipients {
                handle.with_lock(|buf| {
                    buf.send_line(line);
                });
            }
        }

        self.runbook_sidebar
            .record_block_execution(block_id, &target_label, &lines);
        recipients.len()
    }

    pub fn active_left_tab(&self) -> Option<&ConnectedTerminalTab> {
        self.left_tabs.get(self.active_left_index)
    }

    pub fn active_right_tab(&self) -> Option<&ConnectedTerminalTab> {
        self.right_tabs.get(self.active_right_index)
    }

    pub fn set_broadcast_input(&mut self, value: impl Into<String>) {
        self.broadcast_command = value.into();
        self.history_cursor = None;
    }

    pub fn history_up(&mut self) {
        if self.command_history.is_empty() {
            return;
        }
        let next_idx = match self.history_cursor {
            None => {
                self.draft_before_history = self.broadcast_command.clone();
                self.command_history.len() - 1
            }
            Some(0) => 0,
            Some(idx) => idx - 1,
        };
        self.history_cursor = Some(next_idx);
        self.broadcast_command = self.command_history[next_idx].clone();
    }

    pub fn history_down(&mut self) {
        let Some(idx) = self.history_cursor else {
            return;
        };
        if idx + 1 < self.command_history.len() {
            let next_idx = idx + 1;
            self.history_cursor = Some(next_idx);
            self.broadcast_command = self.command_history[next_idx].clone();
        } else {
            self.history_cursor = None;
            self.broadcast_command = self.draft_before_history.clone();
        }
    }

    /// Dispatches `broadcast_command` + `\n` to all tabs matching the selected `BroadcastTarget`,
    /// records the command in `command_history`, and clears `broadcast_command`.
    /// Returns the number of tabs that received the command.
    pub fn dispatch_broadcast_command(&mut self) -> usize {
        let cmd = self.broadcast_command.trim().to_string();
        if cmd.is_empty() {
            return 0;
        }

        let target = self
            .broadcast_target_dropdown
            .selected_item
            .clone()
            .unwrap_or(BroadcastTarget::AllConnectedSessions);

        let mut recipients: Vec<TerminalSessionHandle> = Vec::new();
        match target {
            BroadcastTarget::AllConnectedSessions => {
                for tab in self.left_tabs.iter().chain(self.right_tabs.iter()) {
                    recipients.push(tab.terminal.clone());
                }
            }
            BroadcastTarget::ActiveLeftAndRightSplitPanes => {
                if let Some(left) = self.active_left_tab() {
                    recipients.push(left.terminal.clone());
                }
                if self.is_split_view
                    && let Some(right) = self.active_right_tab()
                {
                    recipients.push(right.terminal.clone());
                }
            }
            BroadcastTarget::SingleTab { tab_id, .. } => {
                for tab in self.left_tabs.iter().chain(self.right_tabs.iter()) {
                    if tab.tab_id == tab_id {
                        recipients.push(tab.terminal.clone());
                        break;
                    }
                }
            }
        }

        for handle in &recipients {
            handle.with_lock(|buf| {
                buf.send_line(&cmd);
            });
        }

        // Record in history (deduplicate consecutive or existing entry, cap at MAX_COMMAND_HISTORY)
        self.command_history.retain(|existing| existing != &cmd);
        self.command_history.push(cmd);
        if self.command_history.len() > MAX_COMMAND_HISTORY {
            let overflow = self.command_history.len() - MAX_COMMAND_HISTORY;
            self.command_history.drain(0..overflow);
        }

        self.broadcast_command.clear();
        self.history_cursor = None;
        self.draft_before_history.clear();

        recipients.len()
    }
}

#[cfg(feature = "gui")]
pub mod gpui_view {
    use super::*;
    use crate::models::session_models::SessionProtocol;
    use crate::theme::app_theme::{AppPalette, NexusTerminalFontFamily};
    use crate::theme::terminal_theme::TerminalPalette;
    use crate::ui::interactive_runbook_sidebar::gpui_view::{
        render_floating_send_progress_dialog, render_interactive_runbook_sidebar,
    };
    use crate::ui::widgets::fuzzy_searchable_dropdown::gpui_widget::render_fuzzy_dropdown_display;
    use gpui::prelude::*;
    use gpui::{div, px, rgb, FontWeight, SharedString};

    pub fn render_nexus_workspace(
        state: &NexusPaneState,
        palette: AppPalette,
        terminal_palette: TerminalPalette,
        font_family: NexusTerminalFontFamily,
    ) -> gpui::Div {
        let left_pane = render_terminal_pane(
            "Left Terminal Pane",
            &state.left_tabs,
            state.active_left_index,
            palette,
            terminal_palette,
            font_family,
        );

        let mut split_row = div().flex_1().flex().gap(px(8.0)).child(left_pane);
        if state.is_split_view {
            split_row = split_row.child(render_terminal_pane(
                "Right Split Pane",
                &state.right_tabs,
                state.active_right_index,
                palette,
                terminal_palette,
                font_family,
            ));
        }
        if state.runbook_sidebar.is_visible {
            split_row = split_row.child(render_interactive_runbook_sidebar(
                &state.runbook_sidebar,
                palette,
            ));
        }

        let active_tunnels = state.tunnel_manager.active_tunnel_count();
        let top_bar = div()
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
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(palette.primary_color))
                            .child("⚡ Nexus Terminal Workspace"),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(rgb(palette.surface_color))
                            .text_size(px(11.0))
                            .text_color(rgb(palette.accent_color))
                            .child(SharedString::from(format!(
                                "Active Jump Tunnels: {}",
                                active_tunnels
                            ))),
                    ),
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
            );

        let broadcast_bar = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(4.0))
            .bg(rgb(palette.surface_secondary))
            .border_1()
            .border_color(rgb(palette.input_border_color))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.accent_color))
                    .child("Broadcast Target:"),
            )
            .child(
                div()
                    .w(px(240.0))
                    .child(render_fuzzy_dropdown_display(
                        &state.broadcast_target_dropdown,
                        palette,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(rgb(palette.background))
                    .border_1()
                    .border_color(rgb(palette.input_border_color))
                    .text_size(px(12.0))
                    .text_color(rgb(if state.broadcast_command.is_empty() {
                        palette.text_muted
                    } else {
                        palette.text_primary
                    }))
                    .child(SharedString::from(if state.broadcast_command.is_empty() {
                        "Type command to broadcast (↑/↓ for history, Enter to send)...".to_string()
                    } else {
                        state.broadcast_command.clone()
                    })),
            )
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(rgb(palette.text_muted))
                    .child(SharedString::from(format!(
                        "History: {}",
                        state.command_history.len()
                    ))),
            )
            .child(
                div()
                    .px(px(12.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(rgb(palette.primary_color))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xFFFFFF))
                    .child("Send ⏎"),
            );

        let mut workspace_col = div()
            .flex()
            .flex_col()
            .size_full()
            .p(px(12.0))
            .gap(px(8.0))
            .bg(rgb(palette.background))
            .child(top_bar)
            .child(split_row)
            .child(broadcast_bar);

        if let Some(progress) = &state.runbook_sidebar.active_send_progress {
            workspace_col = workspace_col.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(render_floating_send_progress_dialog(progress, palette)),
            );
        }

        workspace_col
    }

    fn render_terminal_pane(
        pane_title: &'static str,
        tabs: &[ConnectedTerminalTab],
        active_idx: usize,
        palette: AppPalette,
        terminal_palette: TerminalPalette,
        font_family: NexusTerminalFontFamily,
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
                        .child(SharedString::from(format!("● {}", tab.label))),
                );
            }
        }

        let body = if let Some(active) = tabs.get(active_idx) {
            let s = &active.route.target_session;
            let route_desc = if s.protocol == SessionProtocol::Local {
                "Local OS Shell (ConPTY / PTY)".to_string()
            } else if let Some(jh) = &active.route.jump_host {
                format!(
                    "SSH {}@{}:{} via Jump Host {}:{} ({:?})",
                    s.username, s.host, s.port, jh, active.route.jump_port, s.tunnel_mode
                )
            } else {
                format!("Direct SSH {}@{}:{}", s.username, s.host, s.port)
            };

            let (line_snapshots, cursor_pos, scrollback) = active.terminal.with_lock(|buf| {
                buf.poll_async_output();
                (
                    buf.snapshot_lines(terminal_palette),
                    buf.cursor_position(),
                    buf.scrollback(),
                )
            });

            let mut grid = div()
                .flex_1()
                .p(px(10.0))
                .bg(rgb(terminal_palette.background))
                .font_family(font_family.font_family())
                .text_size(px(13.0))
                .flex()
                .flex_col();

            for line in line_snapshots {
                let mut row_div = div().flex().items_center();
                for span in line.spans {
                    row_div = row_div.child(
                        div()
                            .bg(rgb(span.bg_rgb))
                            .text_color(rgb(span.fg_rgb))
                            .font_weight(if span.bold {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .child(SharedString::from(span.text)),
                    );
                }
                grid = grid.child(row_div);
            }

            let status_strip = div()
                .px(px(10.0))
                .py(px(4.0))
                .bg(rgb(palette.surface_secondary))
                .border_t_1()
                .border_color(rgb(palette.input_border_color))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(11.0))
                .child(
                    div()
                        .text_color(rgb(palette.accent_color))
                        .child(SharedString::from(route_desc)),
                )
                .child(
                    div()
                        .text_color(rgb(palette.text_muted))
                        .child(SharedString::from(format!(
                            "Cursor ({}, {}) | Scrollback: {}",
                            cursor_pos.0, cursor_pos.1, scrollback
                        ))),
                );

            div()
                .flex_1()
                .flex()
                .flex_col()
                .child(grid)
                .child(status_strip)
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
    use crate::models::session_models::{JumpHostMode, SessionProfile};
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
        assert_eq!(state.broadcast_target_dropdown.items.len(), 4);
    }

    #[test]
    fn broadcast_command_dispatches_to_targets_and_navigates_history_with_draft_preservation() {
        let mut mgr = SessionManager::new_in_memory();
        let s1 = mgr.create_session(SessionProfile::new_ssh("NODE_1", "10.0.0.1", 22, "root"));
        let s2 = mgr.create_session(SessionProfile::new_ssh("NODE_2", "10.0.0.2", 22, "root"));

        let mut state = NexusPaneState::default();
        state.open_session(&mgr, &s1, false).unwrap();
        state.open_session(&mgr, &s2, true).unwrap();

        state.set_broadcast_input("uptime");
        let sent_count = state.dispatch_broadcast_command();
        assert_eq!(sent_count, 2);
        assert!(state.broadcast_command.is_empty());

        state.set_broadcast_input("df -h");
        assert_eq!(state.dispatch_broadcast_command(), 2);

        // Verify both terminals received both commands
        state.left_tabs[0].terminal.with_lock(|buf| {
            assert_eq!(
                buf.sent_inputs(),
                &["uptime\n".to_string(), "df -h\n".to_string()]
            );
        });
        state.right_tabs[0].terminal.with_lock(|buf| {
            assert_eq!(
                buf.sent_inputs(),
                &["uptime\n".to_string(), "df -h\n".to_string()]
            );
        });

        // Test Up/Down history navigation with draft preservation
        state.set_broadcast_input("in-progress-draft");
        state.history_up();
        assert_eq!(state.broadcast_command, "df -h");
        state.history_up();
        assert_eq!(state.broadcast_command, "uptime");
        state.history_down();
        assert_eq!(state.broadcast_command, "df -h");
        state.history_down();
        assert_eq!(state.broadcast_command, "in-progress-draft");
    }

    #[test]
    fn closing_jump_host_tab_releases_multiplexed_tunnel_lease() {
        let mut mgr = SessionManager::new_in_memory();
        let jump = mgr.create_session(SessionProfile::new_ssh("BASTION", "10.0.0.254", 22, "root"));
        let mut target = SessionProfile::new_ssh("APP_1", "192.168.1.10", 22, "ubuntu");
        target.jump_host_mode = JumpHostMode::ExistingSession;
        target.jump_session_id = Some(jump.id.clone());
        let target = mgr.create_session(target);

        let mut state = NexusPaneState::default();
        state.open_session(&mgr, &target, false).unwrap();
        assert_eq!(state.tunnel_manager.active_tunnel_count(), 1);

        state.close_left_tab(0);
        assert_eq!(state.tunnel_manager.active_tunnel_count(), 0);
    }

    #[test]
    fn execute_notebook_script_cell_dispatches_lines_to_target_and_updates_progress_dialog() {
        let temp_dir = std::env::temp_dir().join(format!(
            "nexus_fx_nb_exec_test_{}",
            Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let mut mgr = SessionManager::new_in_memory();
        let s1 = mgr.create_session(SessionProfile::new_ssh("OAM_1", "10.0.0.10", 22, "root"));
        let mut state = NexusPaneState::default();
        state.runbook_sidebar = InteractiveRunbookSidebarState::new(&temp_dir);
        state.open_session(&mgr, &s1, false).unwrap();

        state
            .runbook_sidebar
            .create_new_notebook("ops", &["All Connected Sessions".to_string()])
            .unwrap();
        let h_id = state.runbook_sidebar.active_document().unwrap().blocks[0]
            .id
            .clone();
        let cell_id = state
            .runbook_sidebar
            .insert_block_below(
                &h_id,
                crate::models::playbook_models::PlaybookBlockType::ScriptCell,
                &["All Connected Sessions".to_string()],
            )
            .unwrap();
        state
            .runbook_sidebar
            .update_block_content(&cell_id, "echo step1\necho step2");

        let count = state.execute_notebook_script_cell(&cell_id, None);
        assert_eq!(count, 1);

        state.left_tabs[0].terminal.with_lock(|buf| {
            assert_eq!(
                buf.sent_inputs(),
                &["echo step1\n".to_string(), "echo step2\n".to_string()]
            );
        });

        let progress = state
            .runbook_sidebar
            .active_send_progress
            .as_ref()
            .expect("progress dialog state should be populated");
        assert!(progress.is_completed);
        assert_eq!(progress.total_lines, 2);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
