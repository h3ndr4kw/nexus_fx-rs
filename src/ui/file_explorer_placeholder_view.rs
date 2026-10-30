use crate::models::file_explorer_models::ExplorerNodeTarget;
use crate::models::session_models::{SessionProfile, SessionProtocol};
use crate::services::session_manager::SessionManager;
use crate::ui::widgets::fuzzy_searchable_dropdown::FuzzyDropdownState;

pub struct FileExplorerPlaceholderView {
    pub left_target_dropdown: FuzzyDropdownState<ExplorerNodeTarget>,
    pub right_target_dropdown: FuzzyDropdownState<ExplorerNodeTarget>,
}

impl FileExplorerPlaceholderView {
    pub fn new(mgr: &SessionManager) -> Self {
        let targets = Self::build_available_targets(mgr);
        let left_default = targets.first().cloned().unwrap_or_else(ExplorerNodeTarget::local);
        let right_default = left_default.clone();

        Self {
            left_target_dropdown: FuzzyDropdownState::new(
                "explorer_left_target",
                targets.clone(),
                Some(left_default),
                |t| t.display_label(),
                "Select Left Target",
            ),
            right_target_dropdown: FuzzyDropdownState::new(
                "explorer_right_target",
                targets,
                Some(right_default),
                |t| t.display_label(),
                "Select Right Target",
            ),
        }
    }

    pub fn build_available_targets(mgr: &SessionManager) -> Vec<ExplorerNodeTarget> {
        let mut targets = vec![ExplorerNodeTarget::local()];
        for s in mgr.sessions() {
            if s.protocol == SessionProtocol::Ssh {
                let route = mgr.resolve_ssh_route(s).ok();
                let full_label = mgr.get_full_path_label(s);
                targets.push(ExplorerNodeTarget::from_session(
                    s,
                    full_label,
                    route.as_ref().and_then(|r| r.jump_host.clone()),
                    route.as_ref().map(|r| r.jump_port).unwrap_or(22),
                ));
            }
        }
        targets
    }

    pub fn refresh_targets(&mut self, mgr: &SessionManager) {
        let targets = Self::build_available_targets(mgr);
        self.left_target_dropdown.items = targets.clone();
        self.right_target_dropdown.items = targets;
    }

    pub fn open_session_on_right(&mut self, mgr: &SessionManager, session: &SessionProfile) {
        self.refresh_targets(mgr);
        if let Some(found) = self
            .right_target_dropdown
            .items
            .iter()
            .find(|t| t.session_id.as_deref() == Some(session.id.as_str()))
            .cloned()
        {
            self.right_target_dropdown.selected_item = Some(found);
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

    pub fn render_file_explorer_placeholder(
        view: &FileExplorerPlaceholderView,
        palette: AppPalette,
    ) -> gpui::Div {
        let left_label = view.left_target_dropdown.selected_label();
        let right_label = view.right_target_dropdown.selected_label();

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(palette.background))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .px(px(16.0))
                    .py(px(8.0))
                    .bg(rgb(palette.surface_secondary))
                    .border_b_1()
                    .border_color(rgb(palette.input_border_color))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgb(palette.text_color))
                                    .child("Left Target:"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .child(render_fuzzy_dropdown_display(
                                        &view.left_target_dropdown,
                                        palette,
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgb(palette.text_color))
                                    .child("Right Target:"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .child(render_fuzzy_dropdown_display(
                                        &view.right_target_dropdown,
                                        palette,
                                    )),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .p(px(12.0))
                    .flex()
                    .gap(px(12.0))
                    .child(render_explorer_pane("Left Pane", &left_label, palette))
                    .child(render_explorer_pane("Right Pane", &right_label, palette)),
            )
    }

    fn render_explorer_pane(
        title: &'static str,
        target_label: &str,
        palette: AppPalette,
    ) -> gpui::Div {
        div()
            .flex_1()
            .rounded(px(4.0))
            .bg(rgb(palette.surface_color))
            .border_1()
            .border_color(rgb(palette.input_border_color))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.primary_color))
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(palette.text_primary))
                    .child(SharedString::from(format!("Target: {}", target_label))),
            )
    }
}
