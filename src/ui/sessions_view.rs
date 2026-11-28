use crate::models::session_models::{JumpHostMode, SessionFolder, SessionProfile, SessionProtocol};
use crate::services::session_manager::SessionManager;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionRowKind {
    Folder(String),
    Session(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTableRow {
    pub kind: SessionRowKind,
    pub id: String,
    pub name: String,
    pub host: String,
    pub username: String,
    pub protocol_label: String,
    pub port_label: String,
    pub route_label: String,
    pub description: String,
    pub modified_label: String,
}

pub fn format_session_route_label(mgr: &SessionManager, session: &SessionProfile) -> String {
    if session.protocol == SessionProtocol::Local {
        return "Local Shell".to_string();
    }
    match session.jump_host_mode {
        JumpHostMode::Direct => "Direct".to_string(),
        JumpHostMode::ExistingSession => {
            if let Some(jid) = &session.jump_session_id {
                if let Some(j_sess) = mgr.get_session(jid) {
                    format!("Via: {}", j_sess.name)
                } else {
                    "Via: (Missing)".to_string()
                }
            } else {
                "Direct".to_string()
            }
        }
        JumpHostMode::CustomJumpHost => {
            let host = session.custom_jump_host.as_deref().unwrap_or("");
            if host.is_empty() {
                "Direct".to_string()
            } else {
                format!("Via: {}", host)
            }
        }
    }
}

pub fn build_session_table_rows(
    mgr: &SessionManager,
    current_folder_id: Option<&str>,
    search_query: &str,
) -> Vec<SessionTableRow> {
    let (folders, sessions) = mgr.search(search_query, current_folder_id);
    let mut rows = Vec::with_capacity(folders.len() + sessions.len());

    for f in folders {
        rows.push(SessionTableRow {
            kind: SessionRowKind::Folder(f.id.clone()),
            id: f.id,
            name: f.name,
            host: String::new(),
            username: String::new(),
            protocol_label: "FOLDER".to_string(),
            port_label: String::new(),
            route_label: String::new(),
            description: f.description,
            modified_label: f.modified_at.format("%Y-%m-%d %H:%M:%S").to_string(),
        });
    }

    for s in sessions {
        let route_label = format_session_route_label(mgr, &s);
        let is_local = s.protocol == SessionProtocol::Local;
        rows.push(SessionTableRow {
            kind: SessionRowKind::Session(s.id.clone()),
            id: s.id,
            name: s.name,
            host: if is_local {
                "localhost".to_string()
            } else {
                s.host
            },
            username: s.username,
            protocol_label: s.protocol.label().to_string(),
            port_label: if is_local {
                "-".to_string()
            } else {
                s.port.to_string()
            },
            route_label,
            description: s.description,
            modified_label: s.modified_at.format("%Y-%m-%d %H:%M:%S").to_string(),
        });
    }

    rows
}

#[derive(Debug, Clone)]
pub enum SessionsViewEvent {
    ConnectSessions {
        sessions: Vec<SessionProfile>,
        open_in_right_split: bool,
    },
    OpenInFileExplorer(SessionProfile),
    OpenProperties(Option<SessionProfile>),
    CloseDialog,
}

#[derive(Debug, Clone)]
pub struct SessionsViewState {
    pub current_folder_id: Option<String>,
    pub selected_session_id: Option<String>,
    pub selected_folder_id: Option<String>,
    pub search_query: String,
    pub is_dialog_mode: bool,
    pub show_at_startup: bool,
}

impl Default for SessionsViewState {
    fn default() -> Self {
        Self {
            current_folder_id: None,
            selected_session_id: None,
            selected_folder_id: None,
            search_query: String::new(),
            is_dialog_mode: false,
            show_at_startup: true,
        }
    }
}

impl SessionsViewState {
    pub fn navigate_to_folder(&mut self, folder_id: Option<String>) {
        self.current_folder_id = folder_id;
        self.selected_session_id = None;
        self.selected_folder_id = None;
    }

    pub fn navigate_up(&mut self, mgr: &SessionManager) {
        let Some(cur_id) = &self.current_folder_id else {
            return;
        };
        let parent_id = mgr.get_folder(cur_id).and_then(|f| f.parent_id.clone());
        self.navigate_to_folder(parent_id);
    }

    pub fn breadcrumbs(&self, mgr: &SessionManager) -> Vec<SessionFolder> {
        mgr.get_breadcrumb_path(self.current_folder_id.as_deref())
    }
}

#[cfg(feature = "gui")]
pub mod gpui_view {
    use super::*;
    use crate::theme::app_theme::AppPalette;
    use crate::ui::main_workspace::gpui_workspace::MainWorkspace;
    use gpui::prelude::*;
    use gpui::{div, px, rgb, Context, FontWeight, MouseButton, SharedString};

    pub fn render_sessions_table(
        workspace: &MainWorkspace,
        is_startup_modal: bool,
        palette: AppPalette,
        cx: &mut Context<MainWorkspace>,
    ) -> gpui::Div {
        let mgr = workspace.state.session_store.manager();
        let state = if is_startup_modal {
            &workspace.state.startup_dialog_state
        } else {
            &workspace.state.sessions_tab_state
        };

        let rows = build_session_table_rows(mgr, state.current_folder_id.as_deref(), &state.search_query);
        let crumbs = state.breadcrumbs(mgr);
        let crumb_text = if crumbs.is_empty() {
            "All Sessions".to_string()
        } else {
            let names: Vec<&str> = crumbs.iter().map(|c| c.name.as_str()).collect();
            format!("All Sessions > {}", names.join(" > "))
        };

        let mut table = div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(palette.background))
            .p(px(12.0))
            .gap(px(8.0))
            .child(
                // Action Toolbar
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p(px(8.0))
                    .rounded(px(4.0))
                    .bg(rgb(palette.surface_secondary))
                    .border_1()
                    .border_color(rgb(palette.input_border_color))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(interactive_toolbar_btn(
                                "+ New Session",
                                palette.primary_color,
                                0x1E1E1E,
                                palette,
                                move |this, _, cx| {
                                    this.state.create_new_session(is_startup_modal);
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(interactive_toolbar_btn(
                                "+ New Folder",
                                palette.surface_color,
                                palette.text_primary,
                                palette,
                                move |this, _, cx| {
                                    this.state.create_new_folder(is_startup_modal);
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(interactive_toolbar_btn(
                                "Connect",
                                palette.success_color,
                                0x1E1E1E,
                                palette,
                                move |this, _, cx| {
                                    this.state.connect_selected_session(is_startup_modal);
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(interactive_toolbar_btn(
                                "Cut",
                                palette.surface_color,
                                palette.text_primary,
                                palette,
                                move |this, _, cx| {
                                    this.state.cut_selected(is_startup_modal);
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(interactive_toolbar_btn(
                                "Copy",
                                palette.surface_color,
                                palette.text_primary,
                                palette,
                                move |this, _, cx| {
                                    this.state.copy_selected(is_startup_modal);
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(interactive_toolbar_btn(
                                "Paste",
                                palette.surface_color,
                                palette.text_primary,
                                palette,
                                move |this, _, cx| {
                                    this.state.paste_clipboard(is_startup_modal);
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(interactive_toolbar_btn(
                                "Properties",
                                palette.surface_color,
                                palette.text_primary,
                                palette,
                                move |this, _, cx| {
                                    this.state.edit_selected_session(is_startup_modal);
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(interactive_toolbar_btn(
                                "Delete",
                                palette.error_color,
                                palette.text_primary,
                                palette,
                                move |this, _, cx| {
                                    this.state.delete_selected_session_or_folder(is_startup_modal);
                                    cx.notify();
                                },
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(rgb(palette.background))
                            .border_1()
                            .border_color(rgb(palette.input_border_color))
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_color))
                            .child(if state.search_query.is_empty() {
                                SharedString::from("🔍 Search sessions, hosts, users...")
                            } else {
                                SharedString::from(format!("🔍 {}", state.search_query))
                            }),
                    ),
            )
            .child(
                // Breadcrumb bar
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(rgb(palette.surface_color))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(palette.primary_color))
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _win, cx| {
                                    if is_startup_modal {
                                        this.state.startup_dialog_state.navigate_to_folder(None);
                                    } else {
                                        this.state.sessions_tab_state.navigate_to_folder(None);
                                    }
                                    cx.notify();
                                }),
                            )
                            .child(SharedString::from(format!("📁 {}", crumb_text))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(interactive_toolbar_btn(
                                "⬆ Up Folder",
                                palette.surface_secondary,
                                palette.text_primary,
                                palette,
                                move |this, _, cx| {
                                    this.state.navigate_up_folder(is_startup_modal);
                                    cx.notify();
                                },
                                cx,
                            ))
                            .child(interactive_toolbar_btn(
                                "↻ Refresh",
                                palette.surface_secondary,
                                palette.text_primary,
                                palette,
                                |_this, _, cx| {
                                    cx.notify();
                                },
                                cx,
                            )),
                    ),
            )
            .child(
                // Table Header
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .w_full()
                    .h(px(30.0))
                    .px(px(11.0))
                    .whitespace_nowrap()
                    .bg(rgb(palette.surface_secondary))
                    .border_b_1()
                    .border_color(rgb(palette.input_border_color))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(palette.text_color))
                    .child(div().w(px(200.0)).flex_none().overflow_hidden().child("Name"))
                    .child(div().w(px(150.0)).flex_none().overflow_hidden().child("Host"))
                    .child(div().w(px(110.0)).flex_none().overflow_hidden().child("User Name"))
                    .child(div().w(px(80.0)).flex_none().overflow_hidden().child("Protocol"))
                    .child(div().w(px(60.0)).flex_none().overflow_hidden().child("Port"))
                    .child(div().w(px(160.0)).flex_none().overflow_hidden().child("Route / Jump Host"))
                    .child(div().flex_1().min_w_0().overflow_hidden().child("Description"))
                    .child(div().w(px(140.0)).flex_none().overflow_hidden().child("Modified")),
            );

        let mut rows_container = div().flex_1().min_h_0().flex().flex_col().gap(px(2.0)).overflow_hidden();
        for row in rows {
            let is_selected = state.selected_session_id.as_deref() == Some(row.id.as_str())
                || state.selected_folder_id.as_deref() == Some(row.id.as_str());
            let icon = match row.kind {
                SessionRowKind::Folder(_) => "📁",
                SessionRowKind::Session(_) if row.protocol_label == "LOCAL" => "💻",
                SessionRowKind::Session(_) => "⚡",
            };
            let row_id = row.id.clone();
            let is_folder = matches!(row.kind, SessionRowKind::Folder(_));

            rows_container = rows_container.child(
                div()
                    .flex()
                    .items_center()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(3.0))
                    .bg(rgb(if is_selected {
                        palette.surface_secondary
                    } else {
                        palette.surface_color
                    }))
                    .border_1()
                    .border_color(rgb(if is_selected {
                        palette.primary_color
                    } else {
                        palette.surface_color
                    }))
                    .text_size(px(12.0))
                    .text_color(rgb(palette.text_primary))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _win, cx| {
                            if is_folder {
                                this.state.select_or_open_folder(&row_id, is_startup_modal);
                            } else {
                                this.state.select_or_connect_session(&row_id, is_startup_modal);
                            }
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .w(px(200.0))
                            .flex_none()
                            .overflow_hidden()
                            .font_weight(FontWeight::MEDIUM)
                            .child(SharedString::from(format!("{} {}", icon, row.name))),
                    )
                    .child(div().w(px(150.0)).flex_none().overflow_hidden().child(SharedString::from(row.host)))
                    .child(div().w(px(110.0)).flex_none().overflow_hidden().child(SharedString::from(row.username)))
                    .child(
                        div()
                            .w(px(80.0))
                            .flex_none()
                            .overflow_hidden()
                            .text_color(rgb(palette.primary_color))
                            .child(SharedString::from(row.protocol_label)),
                    )
                    .child(div().w(px(60.0)).flex_none().overflow_hidden().child(SharedString::from(row.port_label)))
                    .child(
                        div()
                            .w(px(160.0))
                            .flex_none()
                            .overflow_hidden()
                            .text_color(rgb(palette.accent_color))
                            .child(SharedString::from(row.route_label)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_color(rgb(palette.text_color))
                            .child(SharedString::from(row.description)),
                    )
                    .child(
                        div()
                            .w(px(140.0))
                            .flex_none()
                            .overflow_hidden()
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(SharedString::from(row.modified_label)),
                    ),
            );
        }

        table = table.child(rows_container);

        if is_startup_modal {
            let is_checked = state.show_at_startup;
            table = table.child(
                div()
                    .mt_auto()
                    .pt(px(10.0))
                    .border_t_1()
                    .border_color(rgb(palette.input_border_color))
                    .flex()
                    .items_center()
                    .justify_between()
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
                                    .child("Show this dialog box at startup"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .px(px(16.0))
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
                                            this.state.connect_selected_session(true);
                                            cx.notify();
                                        }),
                                    )
                                    .child("Connect"),
                            )
                            .child(
                                div()
                                    .px(px(16.0))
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
                                            this.state.show_startup_sessions_modal = false;
                                            cx.notify();
                                        }),
                                    )
                                    .child("Close"),
                            ),
                    ),
            );
        }

        table
    }

    fn interactive_toolbar_btn(
        label: &'static str,
        bg_hex: u32,
        text_hex: u32,
        palette: AppPalette,
        on_click: impl Fn(&mut MainWorkspace, &mut gpui::Window, &mut Context<MainWorkspace>)
            + 'static,
        cx: &mut Context<MainWorkspace>,
    ) -> gpui::Div {
        div()
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(4.0))
            .bg(rgb(bg_hex))
            .border_1()
            .border_color(rgb(palette.input_border_color))
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(text_hex))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, win, cx| {
                    on_click(this, win, cx);
                }),
            )
            .child(label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::session_models::{JumpHostMode, SessionProfile};
    use crate::services::session_manager::SessionManager;

    #[test]
    fn build_visible_rows_combines_folders_and_sessions_and_formats_route_column() {
        let mut mgr = SessionManager::new_in_memory();
        let jump = mgr.create_session(SessionProfile::new_ssh("JUMP_OAM", "10.0.0.1", 22, "root"));
        let mut target = SessionProfile::new_ssh("FE_01", "192.168.1.5", 22, "admin");
        target.jump_host_mode = JumpHostMode::ExistingSession;
        target.jump_session_id = Some(jump.id.clone());
        mgr.create_session(target);

        let rows = build_session_table_rows(&mgr, None, "");
        let fe_row = rows.iter().find(|r| r.name == "FE_01").unwrap();
        assert_eq!(fe_row.route_label, "Via: JUMP_OAM");
    }
}
