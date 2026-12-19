//! What a script cell has around its code (`script_cell_widget.dart`): the
//! send button, the target and copy buttons, the override chip and when it was
//! last sent.

use chrono::Local;
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::Enter;
use nexus_core::runbook::models::PlaybookBlock;
use nexus_core::runbook::run::lines_to_send;

use crate::assets::IconName;
use crate::runbook::sidebar::{MONO, RunbookSidebar};
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::AppPalette;

impl RunbookSidebar {
    /// `code` is the box of the cell; `top` the space above it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn script_controls(
        &self,
        index: usize,
        block: &PlaybookBlock,
        target: String,
        overridden: bool,
        top: f32,
        file: &str,
        code: AnyElement,
        p: &'static AppPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = block.id.clone();
        let running = self.is_sending(file, &block.id);
        let sent = block.last_executed_time;
        let selected = lines_to_send(&block.selected_lines(self.editor_selection(&block.id, cx))).len();
        let tip = if running {
            "Sending… click to stop".to_string()
        } else if selected > 0 {
            format!("Send Selected ({selected} {}) to {target}", if selected == 1 { "line" } else { "lines" })
        } else {
            format!("Send to {target}")
        };
        let button = |name: &'static str, icon: IconName, tint: gpui::Hsla, tip: String| {
            div()
                .id((name, index))
                .debug_selector(move || format!("{name}_{index}"))
                .size(px(22.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(p.input_border.with_alpha(0.4).hsla()))
                .tooltip(dart_tooltip(tip))
                // A press here keeps the keyboard, and a selection, in the cell.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(svg().path(icon.path()).size(px(15.0)).text_color(tint))
        };
        let (send_id, pick_id, enter_id) = (id.clone(), id.clone(), id.clone());
        let copy = block.content.clone();
        let (icon, tint) = if running {
            (IconName::Close, p.error.hsla())
        } else if sent.is_some() {
            (IconName::PlayArrow, p.success.hsla())
        } else {
            (IconName::PlayArrow, p.primary.hsla())
        };
        let send = button("runbook_send", icon, tint, tip).on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
            cx.stop_propagation();
            // The second click of a double click would stop what the first started.
            if e.click_count() <= 1 {
                this.run_cell(&send_id, cx);
            }
        }));
        let pick = button("runbook_target", IconName::AltRoute, p.dim_text(0.7).hsla(), "Run this cell on another target (t)".into()).on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.ask_cell_target(Some(pick_id.clone()), cx);
            }),
        );
        let copy = button("runbook_copy", IconName::CopyRounded, p.dim_text(0.7).hsla(), "Copy cell script".into()).on_click(cx.listener(
            move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
            },
        ));
        let label = |text: String, tint: gpui::Hsla| div().px(px(5.0)).rounded(px(4.0)).border_1().border_color(p.input_border.hsla()).bg(p.surface.hsla()).font_family(MONO).text_size(px(10.0)).text_color(tint).max_w(px(260.0)).truncate().child(SharedString::from(text));
        let last_run = sent.map(|at| {
            let time = at.with_timezone(&Local).format("%H:%M:%S");
            let to = block.last_executed_target.clone().unwrap_or_else(|| target.clone());
            label(format!("Sent {time} · {to}"), p.success.hsla())
        });
        div()
            .w_full()
            .relative()
            // Ctrl or Shift with Enter sends instead of making a line.
            .capture_action(cx.listener(move |this, e: &Enter, _: &mut Window, cx| {
                if e.secondary || e.shift {
                    cx.stop_propagation();
                    if this.take_enter() {
                        this.run_cell(&enter_id, cx);
                    }
                }
            }))
            .child(code)
            .child(div().absolute().left(px(12.0)).top(px(top + 8.0)).child(send))
            .child(div().absolute().right(px(30.0)).top(px((top - 14.0).max(0.0))).flex().flex_row().child(pick).child(copy))
            .when(overridden, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(58.0))
                        .top(px((top - 9.0).max(0.0)))
                        .debug_selector(move || format!("runbook_override_{index}"))
                        .child(label(format!("→ {target}"), p.accent.hsla())),
                )
            })
            .children(last_run.map(|l| div().absolute().right(px(12.0)).bottom(px(6.0)).debug_selector(move || format!("runbook_last_run_{index}")).child(l)))
            .into_any_element()
    }
}
