use crate::services::settings_service::SettingsService;
use crate::theme::app_theme::{AppThemeType, NexusTerminalFontFamily};
use crate::theme::terminal_theme::NexusTerminalThemeMode;
use crate::ui::widgets::fuzzy_searchable_dropdown::FuzzyDropdownState;

pub struct SettingsView {
    pub theme_dropdown: FuzzyDropdownState<AppThemeType>,
    pub terminal_theme_dropdown: FuzzyDropdownState<NexusTerminalThemeMode>,
    pub font_dropdown: FuzzyDropdownState<NexusTerminalFontFamily>,
    pub status_message: Option<String>,
}

impl SettingsView {
    pub fn new(settings: &SettingsService) -> Self {
        let current = settings.settings();
        Self {
            theme_dropdown: FuzzyDropdownState::new(
                "settings_app_theme",
                AppThemeType::ALL.to_vec(),
                Some(current.app_theme),
                |t| format!("{} ({})", t.label(), t.id()),
                "Select App Color Theme",
            ),
            terminal_theme_dropdown: FuzzyDropdownState::new(
                "settings_terminal_theme_mode",
                NexusTerminalThemeMode::ALL.to_vec(),
                Some(current.terminal_theme_mode),
                |m| m.label().to_string(),
                "Select Terminal Theme Mode",
            ),
            font_dropdown: FuzzyDropdownState::new(
                "settings_terminal_font",
                NexusTerminalFontFamily::ALL.to_vec(),
                Some(current.nexus_terminal_font_family),
                |f| f.label().to_string(),
                "Select Terminal Font",
            ),
            status_message: None,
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

    pub fn render_settings_view(
        view: &SettingsView,
        show_startup_dialog: bool,
        ssh_logging_enabled: bool,
        palette: AppPalette,
        cx: &mut Context<MainWorkspace>,
    ) -> gpui::Div {
        let mut container = div()
            .flex()
            .flex_col()
            .size_full()
            .p(px(24.0))
            .gap(px(16.0))
            .bg(rgb(palette.background))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.text_primary))
                    .child("Application & Terminal Settings"),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.primary_color))
                    .child("Theme & Font (FuzzySearchableDropdown)"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(170.0))
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_color))
                            .child("App Color Theme:"),
                    )
                    .child(
                        div()
                            .w(px(300.0))
                            .child(render_fuzzy_dropdown_display(&view.theme_dropdown, palette)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(170.0))
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_color))
                            .child("Terminal Theme Mode:"),
                    )
                    .child(
                        div().w(px(300.0)).child(render_fuzzy_dropdown_display(
                            &view.terminal_theme_dropdown,
                            palette,
                        )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .w(px(170.0))
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_color))
                            .child("Terminal Font:"),
                    )
                    .child(
                        div()
                            .w(px(300.0))
                            .child(render_fuzzy_dropdown_display(&view.font_dropdown, palette)),
                    ),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.primary_color))
                    .child("Startup & SSH Session Logging"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _win, cx| {
                            this.state.toggle_startup_dialog_setting();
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
                            .bg(rgb(if show_startup_dialog {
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
                            .child(if show_startup_dialog { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_primary))
                            .child("Show Sessions Manager dialog at startup"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _win, cx| {
                            this.state.toggle_ssh_logging_setting();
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
                            .bg(rgb(if ssh_logging_enabled {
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
                            .child(if ssh_logging_enabled { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_primary))
                            .child("Enable SSH Session Logging globally (logs/ssh_<session>_<timestamp>.log)"),
                    ),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.primary_color))
                    .child("Export / Import Sessions (100% Flutter nexus_fx JSON Compatible)"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .bg(rgb(palette.primary_color))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xFFFFFF))
                            .child("Export Sessions to JSON"),
                    )
                    .child(
                        div()
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .bg(rgb(palette.surface_color))
                            .border_1()
                            .border_color(rgb(palette.primary_color))
                            .text_size(px(12.0))
                            .text_color(rgb(palette.primary_color))
                            .child("Import Sessions from JSON"),
                    ),
            );

        if let Some(msg) = &view.status_message {
            container = container.child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(4.0))
                    .bg(rgb(palette.surface_color))
                    .border_1()
                    .border_color(rgb(palette.success_color))
                    .text_size(px(12.0))
                    .text_color(rgb(palette.success_color))
                    .child(SharedString::from(msg.clone())),
            );
        }

        container
    }
}
