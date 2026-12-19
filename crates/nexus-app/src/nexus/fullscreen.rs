//! Session fullscreen (`session_fullscreen_controller.dart`,
//! `session_fullscreen_overlay.dart`): one session fills the screen.

use std::time::Duration;

use gpui::{
    ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    Task, div, px,
};
use nexus_core::workspace::SessionId;

use crate::nexus::view::NexusView;
use crate::theme::palette::AppPalette;

const HINT: Duration = Duration::from_secs(2);
const BAR_HIDE: Duration = Duration::from_millis(1500);

pub(crate) struct Fullscreen {
    pub session: SessionId,
    /// The window was fullscreen (F11) before: leaving keeps it so.
    pub was_window: bool,
    /// The window has been seen fullscreen; going windowed now ends this.
    pub confirmed: bool,
    pub hint: bool,
    pub bar: bool,
    _hint_timer: Option<Task<()>>,
    bar_timer: Option<Task<()>>,
}

impl Fullscreen {
    pub fn new(session: SessionId, was_window: bool, cx: &mut Context<NexusView>) -> Fullscreen {
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HINT).await;
            let _ = this.update(cx, |view, cx| {
                if let Some(f) = view.fullscreen.as_mut() {
                    f.hint = false;
                    cx.notify();
                }
            });
        });
        Fullscreen { session, was_window, confirmed: false, hint: true, bar: false, _hint_timer: Some(timer), bar_timer: None }
    }
}

impl NexusView {
    /// The pointer came to the top edge or the bar, or left it.
    fn hover_bar(&mut self, over: bool, cx: &mut Context<Self>) {
        let Some(f) = self.fullscreen.as_mut() else { return };
        if over {
            f.bar_timer = None;
            f.bar = true;
            cx.notify();
        } else {
            f.bar_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(BAR_HIDE).await;
                let _ = this.update(cx, |view, cx| {
                    if let Some(f) = view.fullscreen.as_mut() {
                        f.bar = false;
                        cx.notify();
                    }
                });
            }));
        }
    }

    /// Over the terminal: the hint of the way out, and the bar at the top.
    pub(crate) fn fullscreen_overlay(&self, label: SharedString, p: &AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (hint, bar) = self.fullscreen.as_ref().map_or((false, false), |f| (f.hint, f.bar));
        let pill = || {
            div()
                .flex()
                .flex_row()
                .items_center()
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(p.input_border.hsla())
                .bg(p.surface.with_alpha(0.95).hsla())
                .shadow_md()
                .text_size(px(12.0))
                .text_color(p.text.hsla())
        };
        // Only the children take the pointer: the terminal gets the rest.
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("fullscreen-hot-zone")
                    .debug_selector(|| "fullscreen-hot-zone".to_string())
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(6.0))
                    .on_hover(cx.listener(|this, over: &bool, _, cx| this.hover_bar(*over, cx))),
            )
            .children(hint.then(|| {
                div().absolute().bottom(px(24.0)).left(px(16.0)).right(px(16.0)).flex().justify_center().child(
                    pill().debug_selector(|| "fullscreen-hint".to_string()).child("Press Ctrl+Shift+Enter to exit fullscreen"),
                )
            }))
            .children(bar.then(|| {
                div().absolute().top_0().left(px(16.0)).right(px(16.0)).flex().justify_center().child(
                    pill()
                        .id("fullscreen-bar")
                        .debug_selector(|| "fullscreen-bar".to_string())
                        .occlude()
                        .gap(px(12.0))
                        .on_hover(cx.listener(|this, over: &bool, _, cx| this.hover_bar(*over, cx)))
                        .child(div().min_w_0().text_ellipsis().whitespace_nowrap().font_weight(FontWeight::SEMIBOLD).child(label))
                        .child(
                            div()
                                .id("fullscreen-exit")
                                .debug_selector(|| "fullscreen-exit".to_string())
                                .cursor_pointer()
                                .text_color(p.primary.hsla())
                                .child("Exit fullscreen")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.exit_fullscreen(window, cx))),
                        )
                        .child(div().text_size(px(11.0)).text_color(p.dim_text(0.6).hsla()).child("Ctrl+Shift+Enter")),
                )
            }))
    }
}
