//! `FloatingSendProgressDialog`: what is being sent, line by line. Esc cancels
//! a run; once it ended any key closes it, or it closes itself when Settings
//! say so.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, AnyView, App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, Styled, Task, Window, div, px, relative,
};

use crate::assets::IconName;
use crate::theme::Theme;
use crate::widgets::app_dialog::{AppDialogSpec, app_button, app_dialog, dialog_layer};
use crate::widgets::dialog::{Backdrop, ModalOptions, close_modal_view, open_modal_with};

const MONO: &str = crate::theme::MONO;

pub enum RunState {
    Sending,
    Done,
    Failed(String),
}

type OnCancel = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct ProgressDialog {
    focus: FocusHandle,
    target: String,
    pub index: usize,
    pub total: usize,
    pub command: String,
    pub state: RunState,
    /// Seconds after which a finished run closes itself; `None` stays.
    auto_close: Option<u64>,
    remaining: u64,
    on_cancel: OnCancel,
    closing: Option<Task<()>>,
}

impl ProgressDialog {
    pub fn open(
        window: &mut Window,
        cx: &mut App,
        target: String,
        total: usize,
        auto_close: Option<u64>,
        on_cancel: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Entity<ProgressDialog> {
        let focus = cx.focus_handle();
        let view = cx.new(|_| ProgressDialog {
            focus: focus.clone(),
            target,
            index: 1,
            total,
            command: String::new(),
            state: RunState::Sending,
            auto_close,
            remaining: 0,
            on_cancel: Rc::new(on_cancel),
            closing: None,
        });
        // A click beside it does not hide a run that goes on.
        let options = ModalOptions { backdrop: Backdrop::Dim, dismiss_on_barrier: false, ..Default::default() };
        open_modal_with(window, cx, view.clone(), focus, options);
        view
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.closing = None;
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state, RunState::Sending) {
            (self.on_cancel)(window, cx);
        }
        self.close(window, cx);
    }

    pub fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state = RunState::Done;
        if let Some(seconds) = self.auto_close {
            self.remaining = seconds;
            self.closing = Some(cx.spawn_in(window, async move |this, cx| {
                for left in (0..seconds).rev() {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if left > 0 {
                        let _ = this.update(cx, |d, cx| {
                            d.remaining = left;
                            cx.notify();
                        });
                    }
                }
                let _ = this.update_in(cx, |d, window, cx| d.close(window, cx));
            }));
        }
        cx.notify();
    }

    pub fn failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.state = RunState::Failed(message);
        cx.notify();
    }
}

impl Render for ProgressDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let fraction = if matches!(self.state, RunState::Done) { 1.0 } else { (self.index as f32 / self.total.max(1) as f32).clamp(0.0, 1.0) };
        let color = match self.state {
            RunState::Failed(_) => p.error,
            RunState::Done => p.success,
            RunState::Sending => p.primary,
        };
        let status = match &self.state {
            RunState::Sending => format!("Sending line {} of {}", self.index, self.total),
            RunState::Done if self.auto_close.is_some() => format!("Execution Completed ({}s)", self.remaining),
            RunState::Done => "Execution Completed".to_string(),
            RunState::Failed(message) => message.clone(),
        };
        let body = div()
            .debug_selector(|| "runbook_progress".to_string())
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(div().font_family(MONO).text_size(px(12.0)).text_color(p.dim_text(0.8).hsla()).truncate().child(SharedString::from(self.target.clone())))
            .child(div().text_color(color.hsla()).child(SharedString::from(status)))
            .child(
                div()
                    .h(px(6.0))
                    .w_full()
                    .rounded(px(3.0))
                    .bg(p.background.hsla())
                    .child(div().h_full().w(relative(fraction)).rounded(px(3.0)).bg(color.hsla())),
            )
            .child(div().font_family(MONO).text_size(px(12.0)).truncate().child(SharedString::from(self.command.clone())));
        let this = cx.entity();
        let label = if matches!(self.state, RunState::Sending) { "Cancel" } else { "Close" };
        let button = app_button("runbook-progress-button", label, move |window, cx| this.update(cx, |d, cx| d.cancel(window, cx)));
        let header = AppDialogSpec { title: "Sending script".into(), icon: IconName::Terminal, danger: false, width: 440.0 };
        let actions: Vec<AnyElement> = vec![button.into_any_element()];
        div()
            .size_full()
            .track_focus(&self.focus)
            // Every key is this dialog's: Esc cancels, and after the end any key closes.
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                cx.stop_propagation();
                // A key still held from before does nothing.
                if e.is_held {
                    return;
                }
                match this.state {
                    RunState::Sending if e.keystroke.key != "escape" => {}
                    _ => this.cancel(window, cx),
                }
            }))
            .child(dialog_layer(app_dialog(header, body, actions, None, cx)))
    }
}
