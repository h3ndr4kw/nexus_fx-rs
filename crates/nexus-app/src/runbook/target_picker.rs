//! `showRunbookTargetPicker`: where a notebook or one of its cells runs.

use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext, ClickEvent, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, svg,
};
use nexus_core::runbook::run::{ACTIVE_TAB, SYNCED_TARGET};

use crate::assets::IconName;
use crate::theme::Theme;
use crate::widgets::app_dialog::{AppDialogSpec, app_button, app_dialog, dialog_layer};
use crate::widgets::dialog::{close_modal_view, open_modal};

const MONO: &str = crate::theme::MONO;

/// A session that can be picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetOption {
    pub label: String,
    pub connected: bool,
}

/// The rows: what to run on (`None`: as the notebook does), title and subtitle.
#[derive(Clone)]
struct Row {
    value: Option<String>,
    title: String,
    subtitle: SharedString,
    icon: IconName,
    current: bool,
}

type OnPick = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;

pub struct TargetPicker {
    focus: FocusHandle,
    title: &'static str,
    rows: Vec<Row>,
    cursor: usize,
    on_pick: OnPick,
}

pub struct PickerSpec {
    pub title: &'static str,
    /// The tabs the Command Pane sends to now.
    pub synced: Vec<String>,
    /// The sessions, without "Active Tab".
    pub sessions: Vec<TargetOption>,
    pub current: String,
    /// For a cell: the notebook's target, and whether the cell follows it.
    pub inherit: Option<(String, bool)>,
}

impl TargetPicker {
    pub fn open(window: &mut Window, cx: &mut App, spec: PickerSpec, on_pick: impl Fn(Option<String>, &mut Window, &mut App) + 'static) {
        let follows = spec.inherit.as_ref().is_some_and(|i| i.1);
        let mut rows = Vec::new();
        if let Some((notebook, _)) = &spec.inherit {
            rows.push(Row { value: None, title: format!("Notebook target ({notebook})"), subtitle: "Follow the notebook".into(), icon: IconName::MenuBookRounded, current: follows });
        }
        rows.push(Row {
            value: Some(SYNCED_TARGET.to_string()),
            title: "Broadcast".to_string(),
            subtitle: if spec.synced.is_empty() { "Pick nodes in the Command Pane".into() } else { spec.synced.join(", ").into() },
            icon: IconName::CampaignOutlined,
            current: !follows && spec.current == SYNCED_TARGET,
        });
        rows.push(Row {
            value: Some(ACTIVE_TAB.to_string()),
            title: ACTIVE_TAB.to_string(),
            subtitle: "Whichever terminal tab has focus when you run".into(),
            icon: IconName::Terminal,
            current: !follows && spec.current == ACTIVE_TAB,
        });
        // Connected ones first.
        let mut sessions = spec.sessions;
        sessions.sort_by_key(|s| !s.connected);
        rows.extend(sessions.into_iter().map(|s| Row {
            current: !follows && spec.current == s.label,
            value: Some(s.label.clone()),
            title: s.label,
            subtitle: if s.connected { "Connected".into() } else { "Not connected".into() },
            icon: IconName::DnsOutlined,
        }));
        // A target that is gone leaves no current row: Enter then takes the
        // Active Tab, never the broadcast above it.
        let active_tab = rows.iter().position(|r| r.value.as_deref() == Some(ACTIVE_TAB));
        let cursor = rows.iter().position(|r| r.current).or(active_tab).unwrap_or(0);
        let focus = cx.focus_handle();
        let view = cx.new(|_| TargetPicker { focus: focus.clone(), title: spec.title, rows, cursor, on_pick: Rc::new(on_pick) });
        open_modal(window, cx, view, focus);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        let value = row.value.clone();
        self.close(window, cx);
        (self.on_pick)(value, window, cx);
    }
}

impl Render for TargetPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let rows: Vec<AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                div()
                    .id(("runbook-target", i))
                    .debug_selector(move || format!("runbook_target_{i}"))
                    .px(px(8.0))
                    .py(px(6.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .when(i == self.cursor, |d| d.bg(p.primary.with_alpha(0.15).hsla()))
                    .hover(|s| s.bg(p.primary.with_alpha(0.1).hsla()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.choose(i, window, cx)))
                    .child(svg().path(row.icon.path()).size(px(15.0)).flex_shrink_0().text_color(p.primary.hsla()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().font_family(MONO).text_size(px(12.0)).truncate().child(SharedString::from(row.title.clone())))
                            .child(div().text_size(px(11.0)).text_color(p.dim_text(0.6).hsla()).child(row.subtitle.clone())),
                    )
                    .when(row.current, |d| d.child(div().text_size(px(11.0)).text_color(p.primary.hsla()).child("current")))
                    .into_any_element()
            })
            .collect();
        let body = div().id("runbook-target-list").max_h(px(360.0)).overflow_y_scroll().flex().flex_col().children(rows);
        let view: AnyView = cx.entity().into();
        let cancel = app_button("runbook-target-cancel", "Cancel", move |window, cx| close_modal_view(window, cx, &view));
        let header = AppDialogSpec { title: self.title.into(), icon: IconName::Terminal, danger: false, width: 420.0 };
        let actions: Vec<AnyElement> = vec![cancel.into_any_element()];
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let last = this.rows.len().saturating_sub(1);
                match e.keystroke.key.as_str() {
                    "down" | "j" => this.cursor = (this.cursor + 1).min(last),
                    "up" | "k" => this.cursor = this.cursor.saturating_sub(1),
                    "enter" => this.choose(this.cursor, window, cx),
                    // Esc goes on to the window, which closes the dialog.
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(dialog_layer(app_dialog(header, body, actions, None, cx)))
    }
}
