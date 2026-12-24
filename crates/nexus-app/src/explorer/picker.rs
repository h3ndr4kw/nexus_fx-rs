//! The node picker: this computer, its drives, the saved SSH sessions, or a
//! custom host (`file_explorer_node_picker_dialog.dart`). It is drawn as the
//! command palette is.

use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext, BoxShadow, ClickEvent, Context, Entity, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Window,
    div, point, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{Input, InputEvent, InputState};
use nexus_core::files::{LocalDrive, NodeTarget, local_drives};
use nexus_core::workspace::Workspace;

use crate::assets::IconName;
use crate::explorer::dialogs::{CredentialsDialog, CustomSshDialog};
use crate::explorer::model::stored_password;
use crate::palette::view::{ROW_HEIGHT, badge, move_selection};
use crate::shell::title_bar::dart_tooltip;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::dialog::{Backdrop, ModalOptions, close_modal_view, open_modal_with, swallow_mouse_down};

/// `PaletteFrame` defaults.
const WIDTH: f32 = 620.0;
const MAX_BODY_HEIGHT: f32 = 380.0;
const TOP_MARGIN: f32 = 60.0;

/// A row of the picker: a node, or a drive of this computer.
#[derive(Clone)]
pub struct Choice {
    node: NodeTarget,
    drive: Option<LocalDrive>,
}

impl Choice {
    fn title(&self) -> String {
        match self.drive {
            // As the source selector then names it (`source_label`).
            Some(d) => format!("Local Drive ({})", d.letter),
            None => node_title(&self.node).to_string(),
        }
    }

    fn subtitle(&self) -> String {
        match self.drive {
            Some(d) => format!("{} · {}", d.root(), d.kind.label()),
            None => node_subtitle(&self.node),
        }
    }
}

/// The rows: each drive comes under this computer, before the sessions.
pub fn choices(nodes: Vec<NodeTarget>, drives: &[LocalDrive]) -> Vec<Choice> {
    let mut rows = Vec::new();
    for node in nodes {
        let local = node.is_local();
        rows.push(Choice { node, drive: None });
        if local {
            rows.extend(drives.iter().map(|&d| Choice { node: NodeTarget::Local, drive: Some(d) }));
        }
    }
    rows
}

/// The rows whose title, host or drive root holds `query`, whatever the case.
pub fn matching(rows: &[Choice], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(_, row)| {
            query.is_empty()
                || row.title().to_lowercase().contains(&query)
                || row.drive.is_some_and(|d| d.root().to_lowercase().contains(&query))
                || row.node.endpoint().is_some_and(|e| e.host.to_lowercase().contains(&query))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The rows marked `ACTIVE` for a pane on `current` in the folder `dir`: on
/// this computer its drive, or `Local Filesystem` when no drive holds it.
pub fn active_rows(rows: &[Choice], current: &NodeTarget, dir: &str) -> Vec<bool> {
    let on_drive = |row: &Choice| current.is_local() && row.drive.is_some_and(|d| d.holds(dir));
    let any = rows.iter().any(on_drive);
    rows.iter()
        .map(|row| match row.drive {
            Some(_) => on_drive(row),
            None => is_current(&row.node, current) && !(any && row.node.is_local()),
        })
        .collect()
}

pub fn node_title(node: &NodeTarget) -> &str {
    if node.is_local() { "Local Filesystem" } else { node.label() }
}

pub fn node_subtitle(node: &NodeTarget) -> String {
    match node.endpoint() {
        None => "Browse this computer".to_string(),
        Some(e) => format!("Host: {} · User: {}", e.host, e.username),
    }
}

/// `ACTIVE`: the same kind of node on the same host as the pane's.
pub fn is_current(node: &NodeTarget, current: &NodeTarget) -> bool {
    match (node.endpoint(), current.endpoint()) {
        (None, None) => true,
        (Some(a), Some(b)) => a.host == b.host,
        _ => false,
    }
}

/// What the list says when it has no row.
pub fn empty_text(query: &str, saved_sessions: usize) -> String {
    let query = query.trim();
    if query.is_empty() && saved_sessions == 0 {
        "No saved SSH sessions yet. Add one in Sessions, or connect a custom node below.".to_string()
    } else {
        format!("No node matches '{query}'.\nClear the filter or connect a custom SSH node below.")
    }
}

/// The node, and the folder to start in when it is not the node's own.
type OnSelect = Rc<dyn Fn(NodeTarget, Option<String>, &mut Window, &mut App)>;

pub struct NodePicker {
    workspace: Workspace,
    rows: Vec<Choice>,
    active: Vec<bool>,
    shown: Vec<usize>,
    selected: usize,
    input: Entity<InputState>,
    scroll: ScrollHandle,
    on_select: OnSelect,
    _changes: Subscription,
}

impl NodePicker {
    /// Opens the picker for a pane that is on `current` in the folder `dir`
    /// (empty for a pane that is not there yet). A choice closes
    /// it and calls `on_select`; Escape, Cancel or a click outside closes
    /// it without.
    pub fn open(
        window: &mut Window,
        cx: &mut App,
        workspace: Workspace,
        current: NodeTarget,
        dir: &str,
        on_select: impl Fn(NodeTarget, Option<String>, &mut Window, &mut App) + 'static,
    ) {
        let rows = choices(workspace.explorer_nodes(), &local_drives());
        let active = active_rows(&rows, &current, dir);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search nodes..."));
        let focus = input.read(cx).focus_handle(cx);
        let picker = cx.new(|cx| {
            let changes = cx.subscribe_in(&input, window, |this: &mut NodePicker, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.shown = matching(&this.rows, &input.read(cx).value());
                    this.selected = 0;
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
            });
            NodePicker {
                workspace,
                shown: matching(&rows, ""),
                rows,
                active,
                selected: 0,
                input: input.clone(),
                scroll: ScrollHandle::new(),
                on_select: Rc::new(on_select),
                _changes: changes,
            }
        });
        let options = ModalOptions { backdrop: Backdrop::Clear, ..Default::default() };
        open_modal_with(window, cx, AnyView::from(picker), focus, options);
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
    }

    fn choose(&mut self, node: NodeTarget, start: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        (self.on_select)(node, start, window, cx);
    }

    fn choose_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Choice { node, drive } = self.rows[index].clone();
        self.choose(node, drive.map(LocalDrive::root), window, cx);
    }

    fn choose_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(&i) = self.shown.get(self.selected) {
            self.choose_row(i, window, cx);
        }
    }

    /// Other credentials for a saved session, for this choice only.
    fn edit_credentials(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let node = self.rows[index].node.clone();
        let Some(endpoint) = node.endpoint() else { return };
        let this = cx.entity().downgrade();
        let username = endpoint.username.clone();
        let password = stored_password(&node);
        CredentialsDialog::open(window, cx, format!("Credentials: {}", node.label()), "Save & Select", username, password, move |username, password, window, cx| {
            let node = node.with_credentials(&username, &password);
            let _ = this.update(cx, |this, cx| this.choose(node, None, window, cx));
        });
    }

    fn connect_custom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        CustomSshDialog::open(window, cx, move |host, port, username, password, window, cx| {
            let _ = this.update(cx, |this, cx| {
                let node = this.workspace.custom_node(&host, Some(port), &username, &password);
                this.choose(node, None, window, cx);
            });
        });
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "up" | "down" => {
                let delta = if e.keystroke.key == "down" { 1 } else { -1 };
                self.selected = move_selection(self.selected, self.shown.len(), delta);
                self.scroll.scroll_to_item(self.selected);
                cx.notify();
                cx.stop_propagation();
            }
            "enter" => {
                self.choose_selected(window, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn render_row(&self, row: usize, index: usize, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let choice = &self.rows[index];
        let node = &choice.node;
        let selected = row == self.selected;
        let accent = p.primary;
        let (glyph, tag, tag_color) = if node.is_local() {
            (if choice.drive.is_some() { IconName::StorageRounded } else { IconName::Computer }, "LOCAL", p.adaptive(Rgba8::hex(0x64B5F6)))
        } else if node.session_id().is_some() {
            (IconName::CloudQueue, "SSH", p.adaptive(Rgba8::hex(0xFF7043)))
        } else {
            (IconName::Terminal, "SSH", p.adaptive(Rgba8::hex(0xFF7043)))
        };
        let key = (!node.is_local()).then(|| {
            div()
                .id(("fe-node-key", row))
                .debug_selector(move || format!("fe-node-key-{row}"))
                .ml(px(8.0))
                .p(px(6.0))
                .rounded(px(4.0))
                .flex_shrink_0()
                .cursor_pointer()
                .hover(|s| s.bg(p.text.with_alpha(0.08).hsla()))
                .tooltip(dart_tooltip(format!("Edit Credentials for {}", node.label())))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.edit_credentials(index, window, cx);
                }))
                .child(svg().path(IconName::Key.path()).size(px(14.0)).text_color(p.text.hsla()))
        });
        div()
            .id(("fe-node", row))
            .debug_selector(move || format!("fe-node-{row}"))
            .relative()
            .h(px(ROW_HEIGHT))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .cursor_pointer()
            .when(selected, |d| d.bg(accent.with_alpha(0.08).hsla()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.choose_row(index, window, cx);
            }))
            .child(div().w(px(3.0)).h_full().flex_shrink_0().when(selected, |d| d.bg(accent.hsla())))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .pl(px(10.0))
                    .pr(px(16.0))
                    .child(
                        div()
                            .size(px(32.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(if selected { accent.with_alpha(0.35) } else { p.input_border }.hsla())
                            .bg(if selected { accent.with_alpha(0.15) } else { p.surface_secondary() }.hsla())
                            .child(svg().path(glyph.path()).size(px(16.0)).text_color(if selected { accent } else { p.text }.hsla())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ml(px(14.0))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(p.primary_text().hsla())
                                    .child(choice.title()),
                            )
                            .child(
                                div()
                                    .mt(px(2.0))
                                    .truncate()
                                    .text_size(px(11.0))
                                    .text_color(if selected { accent } else { p.muted() }.hsla())
                                    .child(choice.subtitle()),
                            ),
                    )
                    .children(key)
                    .when(self.active[index], |d| d.child(div().ml(px(8.0)).child(badge("ACTIVE", p.accent))))
                    .child(div().ml(px(8.0)).child(badge(tag, tag_color))),
            )
            .child(div().absolute().bottom_0().left_0().right_0().h(px(1.0)).bg(p.input_border.hsla()))
            .into_any_element()
    }
}

impl Render for NodePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let body = if self.shown.is_empty() {
            let query = self.input.read(cx).value();
            let saved = self.rows.iter().filter(|r| !r.node.is_local()).count();
            div()
                .debug_selector(|| "fe-node-empty".to_string())
                .p(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .text_size(px(12.0))
                .text_color(p.muted().hsla())
                .children(empty_text(&query, saved).lines().map(|line| div().child(line.to_string())).collect::<Vec<_>>())
                .into_any_element()
        } else {
            let rows: Vec<AnyElement> =
                self.shown.clone().into_iter().enumerate().map(|(row, index)| self.render_row(row, index, p, cx)).collect();
            div()
                .id("fe-node-rows")
                .max_h(px(MAX_BODY_HEIGHT))
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(rows)
                .into_any_element()
        };
        let foot_button = |id: &'static str, label: &'static str, glyph: Option<IconName>, ink: Rgba8| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(10.0))
                .py(px(7.0))
                .flex()
                .flex_row()
                .items_center()
                .rounded(px(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(p.text.with_alpha(0.06).hsla()))
                .when_some(glyph, |d, g| d.child(svg().path(g.path()).size(px(16.0)).mr(px(8.0)).text_color(ink.hsla())))
                .child(div().text_size(px(12.0)).text_color(ink.hsla()).child(label))
        };
        let footer = div()
            .px(px(8.0))
            .py(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                foot_button("fe-node-custom", "Connect Custom SSH Node...", Some(IconName::AddLink), p.primary)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.connect_custom(window, cx))),
            )
            .child(
                foot_button("fe-node-cancel", "Cancel", None, p.text)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close(window, cx))),
            );
        let line = || div().h(px(1.0)).w_full().flex_shrink_0().bg(p.input_border.hsla());
        div().size_full().flex().flex_col().items_center().px(px(40.0)).child(swallow_mouse_down(
            div()
                .id("fe-node-picker")
                .debug_selector(|| "fe-node-picker".to_string())
                .mt(px(TOP_MARGIN))
                .w(px(WIDTH))
                .max_w_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .rounded(px(10.0))
                .bg(p.surface.hsla())
                .border_1()
                .border_color(p.input_border.hsla())
                .shadow(vec![BoxShadow {
                    color: Rgba8 { r: 0, g: 0, b: 0, a: 0x80 }.hsla(),
                    offset: point(px(0.0), px(10.0)),
                    blur_radius: px(20.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.on_key(e, window, cx)))
                .child(
                    div()
                        .px(px(16.0))
                        .py(px(14.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .child(svg().path(IconName::Search.path()).size(px(20.0)).flex_shrink_0().text_color(p.primary.hsla()))
                        .child(
                            div()
                                .flex_1()
                                .ml(px(12.0))
                                .text_size(px(14.0))
                                .child(Input::new(&self.input).appearance(false).bordered(false).focus_bordered(false)),
                        ),
                )
                .child(line())
                .child(body)
                .child(line())
                .child(footer),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::files::DriveKind;
    use std::path::Path;

    fn nodes() -> Vec<NodeTarget> {
        vec![
            NodeTarget::Local,
            NodeTarget::custom("10.0.0.5", None, "admin", "", Path::new("h")),
            NodeTarget::custom("f5.lab.example", None, "", "", Path::new("h")),
        ]
    }

    #[test]
    fn a_query_matches_the_label_or_the_host_whatever_the_case() {
        let nodes = choices(nodes(), &[]);
        assert_eq!(matching(&nodes, ""), vec![0, 1, 2]);
        assert_eq!(matching(&nodes, "  "), vec![0, 1, 2]);
        assert_eq!(matching(&nodes, "LOCAL"), vec![0]);
        assert_eq!(matching(&nodes, "F5.LAB"), vec![2]);
        assert_eq!(matching(&nodes, "ssh ("), vec![1, 2]);
        assert_eq!(matching(&nodes, "nothing"), Vec::<usize>::new());
    }

    #[test]
    fn each_drive_is_a_row_under_this_computer() {
        let drives = [LocalDrive { letter: 'C', kind: DriveKind::Disk }, LocalDrive { letter: 'D', kind: DriveKind::Network }];
        let rows = choices(nodes(), &drives);
        let titles: Vec<String> = rows.iter().map(Choice::title).collect();
        assert_eq!(titles, ["Local Filesystem", "Local Drive (C)", "Local Drive (D)", "SSH (10.0.0.5)", "SSH (f5.lab.example)"]);
        assert_eq!(rows[2].subtitle(), r"D:\ · Network drive");
        assert_eq!(matching(&rows, "d:"), vec![2]);
        assert_eq!(matching(&rows, "local"), vec![0, 1, 2]);
        // One row is the pane's own.
        let active = |node: &NodeTarget, dir: &str| -> Vec<usize> {
            active_rows(&rows, node, dir).iter().enumerate().filter(|(_, a)| **a).map(|(i, _)| i).collect()
        };
        assert_eq!(active(&NodeTarget::Local, r"d:\work"), [2]);
        assert_eq!(active(&NodeTarget::Local, r"\\server\share"), [0]);
        assert_eq!(active(&NodeTarget::Local, ""), [0]);
        assert_eq!(active(&rows[3].node, "/D:"), [3]);
    }

    #[test]
    fn a_row_names_its_node_and_marks_the_panes_own() {
        let nodes = nodes();
        assert_eq!(node_title(&nodes[0]), "Local Filesystem");
        assert_eq!(node_subtitle(&nodes[0]), "Browse this computer");
        assert_eq!(node_title(&nodes[1]), "SSH (10.0.0.5)");
        assert_eq!(node_subtitle(&nodes[1]), "Host: 10.0.0.5 · User: admin");
        assert_eq!(node_subtitle(&nodes[2]), "Host: f5.lab.example · User: root");
        assert!(is_current(&nodes[0], &NodeTarget::Local));
        assert!(!is_current(&nodes[1], &NodeTarget::Local));
        assert!(is_current(&nodes[1], &NodeTarget::custom("10.0.0.5", Some(2222), "other", "", Path::new("h"))));
        assert!(!is_current(&nodes[1], &nodes[2]));
    }

    #[test]
    fn an_empty_list_says_why() {
        assert_eq!(empty_text("", 0), "No saved SSH sessions yet. Add one in Sessions, or connect a custom node below.");
        assert_eq!(empty_text("zz", 0), "No node matches 'zz'.\nClear the filter or connect a custom SSH node below.");
        assert_eq!(empty_text(" zz ", 3), "No node matches 'zz'.\nClear the filter or connect a custom SSH node below.");
    }
}
